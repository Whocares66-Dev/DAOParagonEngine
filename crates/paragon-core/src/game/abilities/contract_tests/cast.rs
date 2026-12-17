//! The use-ability command's requirements: the use's sub-actions as its host plays them (game/cast/use_ability.rs): the
//! pending step, the use step and its impact, the stance and the cast clip, the aim, the sub-actions' release and
//! order, the use's end. The conjure's own are conjure.rs's.

use super::*;
use crate::game::carrier::recorded::Recorded;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::Impacts;
use crate::game::cast::use_ability::{CastPhase, Casting};
use crate::game::commands::{SUBACTION_CONJURE, USE_ABILITY};
use crate::game::swing::{AIM, AIM_LOOP, FIRE, WITHDRAW};
use crate::scripting::events::EventData;
use crate::test_support::Tables;

// The use's host and its situations.

/// An aim's phase with its loop, Fire and Withdraw steps due at `steps` (none for a step let go), its impact at 10 s
/// and its end at 20 s.
fn aimed(steps: (Option<f32>, Option<f32>, Option<f32>)) -> CastPhase {
    CastPhase::Aimed {
        wait: (0.0, 0.0),
        loop_at: steps.0,
        fire_at: steps.1,
        withdraw_at: steps.2,
        impact_at: AIM_IMPACT_AT,
        impacted: false,
        until: AIM_UNTIL,
    }
}

/// The aimed phases' impact and end.
const AIM_IMPACT_AT: f32 = 10.0;
const AIM_UNTIL: f32 = 20.0;

/// A host with clips for the aim's loop, Fire and Withdraw, at `now`.
fn aim_host(now: f32) -> Recorded {
    Recorded {
        now,
        clips: [(AIM_LOOP, 1.0), (FIRE, 1.0), (WITHDRAW, 1.0)].into_iter().collect(),
        ..Recorded::default()
    }
}

/// The aim's loop, Fire and Withdraw steps still due, and its impact, impacted and end, of an aimed phase.
fn aim_steps(phase: &CastPhase) -> ((Option<f32>, Option<f32>, Option<f32>), (f32, bool, f32)) {
    let CastPhase::Aimed {
        loop_at,
        fire_at,
        withdraw_at,
        impact_at,
        impacted,
        until,
        ..
    } = *phase
    else {
        panic!("the use left its aim");
    };
    ((loop_at, fire_at, withdraw_at), (impact_at, impacted, until))
}

/// Fixture: the moment the aimed use's stance is over and its steps are queued.
const AIM_BEGINS: f32 = 3.0;
/// Fixture: the caster's Aim clip's length.
const AIM_SECONDS: f32 = 1.0;
/// Fixture: its Fire clip's length.
const FIRE_SECONDS: f32 = 0.8;
/// Fixture: the direct cast's row, the use's cast clip where it does not aim.
pub(super) const CAST_ROW: i32 = 246;

/// An aimed use that saw its target (`aim_fire`) past its stance at [`AIM_BEGINS`], the caster's attack time `duration`
/// and aim loop `aim_loop` as its scripts set them: the use's phase and the host that played it.
fn aim(duration: Option<f32>, aim_loop: Option<f32>, aim_fire: bool) -> (CastPhase, Recorded) {
    let mut world = World::default();
    let (caster, _, mut state) = casting(&mut world, CastPhase::Stance { until: 0.0 });
    state.aim_fire = aim_fire;
    state.row.cast_anim = CAST_ROW;
    let combat = &mut world.creature_data_mut(caster).combat;
    if let Some(seconds) = duration {
        combat.set_attack_duration(seconds);
    }
    if let Some(seconds) = aim_loop {
        combat.set_aim_loop_duration(seconds);
    }
    let mut host = Recorded {
        now: AIM_BEGINS,
        clips: [
            (AIM, AIM_SECONDS),
            (AIM_LOOP, 1.0),
            (FIRE, FIRE_SECONDS),
            (WITHDRAW, 0.4),
            (CAST_ROW, 1.0),
        ]
        .into_iter()
        .collect(),
        step_ms: 1000,
        ..Recorded::default()
    };
    let (left, _) = step_use(&mut world, None, state, &mut host, caster);
    (left.expect("the use goes on").phase, host)
}

/// A bar a cut-off conjure left partway and held.
const LEFT_PARTWAY: crate::game::cast::SubActionProgress = crate::game::cast::SubActionProgress {
    kind: SUBACTION_CONJURE,
    value: 0.4,
    held: true,
};

/// Fixture: ability 1's row, a spell (AbilityType 2) of Range 1, so its use asks no striking reach.
const SPELL_ROW: Tables = Tables {
    ints: &[
        (abi_base::ID, "AbilityType", 1, 2),
        (abi_base::ID, "TargetType", 1, 4),
        (abi_base::ID, "Range", 1, 1),
        (abi_base::ID, "CastAnim", 1, 0),
    ],
    ..Tables::NONE
};

/// Fixture: the result and the vector CAST_START's SetAbilityResult left in the caster's record.
const RESULT: i32 = 3;
const RECORD_POINT: Vec3 = Vec3::new(2.0, 0.0, 0.0);

/// Sub-action 8 (`CSSubActionHandler::UseAbility` 0x007A7440) run once on a use of ability 1 whose row's CastAnim is
/// `cast_anim` and Flags `flags`, `aim_fire` as its pending step left it, the caster's cast record as CAST_START's
/// SetAbilityResult fills it; `prepare` sets up the use. What is left of the use, the ABILITY_CAST_IMPACTs queued,
/// the caster and the target.
fn use_step(
    cast_anim: i32,
    flags: i32,
    aim_fire: bool,
    host: &mut Recorded,
    prepare: impl FnOnce(&mut Casting),
) -> (Option<Casting>, Vec<(u32, EventData)>, u32, u32) {
    let mut world = World::default();
    let (caster, target, mut state) = casting(&mut world, CastPhase::Approach);
    state.row.cast_anim = cast_anim;
    state.row.flags = flags;
    state.aim_fire = aim_fire;
    prepare(&mut state);
    let record = crate::game::combat::CastRecord {
        ability: 1,
        target,
        resistance: RESULT,
        point: RECORD_POINT,
        ..crate::game::combat::CastRecord::RESET
    };
    with_cast_record(&mut world, caster, record);
    let rows = TableRows::default().with(&SPELL_ROW);
    let left = rule_with(&mut world, &rows, |f| {
        let (answer, _) = state.cast(&mut f.game, host, caster);
        (!matches!(answer, Answer::Failed(_))).then_some(state)
    });
    host.hear_plays(&world, caster);
    (left, impacts_queued(&mut world), caster, target)
}

/// When COMMAND_PENDING answers a use with anything but success, the use-ability command shall immediately fail it with
/// -1, queuing no conjure and leaving the progress record. [UseAbilityPending 0x007A83F0: JNZ at 0x007A864E]
#[test]
fn a_refused_pending_step_fails_the_use_and_queues_nothing() {
    for answer in [0, 2, -5] {
        let (left, host, world, caster) = first_conjure_answered(answer, CONJURE_ANIM, 0.5, 1.0, |w, c, _| {
            with_progress(w, c, LEFT_PARTWAY);
        });
        assert!(left.is_none(), "answer {answer}: the use ends");
        assert_eq!(
            world.command_ends(caster).last().map(|e| (e.kind, e.status)),
            Some((USE_ABILITY, -1)),
            "answer {answer}"
        );
        assert!(host.played.is_empty(), "answer {answer}: no conjure");
        assert_eq!(progress(&world, caster), LEFT_PARTWAY, "answer {answer}");
    }
}

/// When COMMAND_PENDING allows a use, the use-ability command shall immediately clear the progress record, then begin
/// in this order the conjure (7) and the use (8). [UseAbilityPending 0x007A83F0: 0x007A86BD, 0x007A871E,
/// 0x007A873E..0x007A8749, 0x007A8781]
#[test]
fn an_allowed_pending_step_clears_the_bar_then_begins_the_conjure() {
    let (left, _, world, caster) = first_conjure(CONJURE_ANIM, 0.5, 1.0, |w, c, _| {
        with_progress(w, c, LEFT_PARTWAY);
    });
    let bar = progress(&world, caster);
    assert_eq!((bar.value, bar.held), (0.0, false), "cleared before the conjure");
    let left = left.expect("the use goes on");
    let CastPhase::Conjure { from, until, .. } = left.phase else {
        panic!("the conjure is not the step under way");
    };
    assert_eq!((from, until), (3.0, 3.5), "the conjure first, the use after it");
    assert!(world.command_ends(caster).is_empty());
}

/// When COMMAND_PENDING allows a use, the use-ability command shall immediately ask the aim exactly when the row's
/// Flags bit 0 is set, the use step otherwise keeping its instant impact. [UseAbilityPending 0x007A83F0: 0x007A874D,
/// 0x007A876F, 0x007A8700]
#[test]
fn an_allowed_use_asks_the_aim_by_flags_bit_0() {
    struct Row {
        case: &'static str,
        flags: i32,
        aims: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "bit 0", flags: 1, aims: true },
        Row { case: "no flag", flags: 0, aims: false },
        Row { case: "bit 1 alone", flags: 2, aims: false },
        Row { case: "bits 0 and 1", flags: 3, aims: true },
    ];
    for row in rows {
        let (left, ..) = first_conjure(CONJURE_ANIM, 0.5, 1.0, |_, _, s| s.row.flags = row.flags);
        assert_eq!(left.expect("the use goes on").aim_fire, row.aims, "{}", row.case);
    }
}

/// When a use step first runs past CAST_START, the use-ability command shall immediately raise the record's impact for
/// no cast row and Flags bit 0 clear, none if aimed, and leave it to a cast row's clip. [UseAbility 0x007A7440:
/// 0x007A761E, 0x007A7642, 0x007A7693, 0x007A76AB, 0x007A781A, 0x007A781F]
#[test]
fn the_use_step_raises_the_impact_itself_only_with_no_cast_row() {
    struct Row {
        case: &'static str,
        cast_anim: i32,
        flags: i32,
        impacts: usize,
        played: &'static [i32],
        casting: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "no cast row: the record's impact, at once", cast_anim: 0, flags: 0, impacts: 1, played: &[], casting: false },
        Row { case: "no cast row, aimed, no aim: none", cast_anim: 0, flags: 1, impacts: 0, played: &[], casting: false },
        Row { case: "a cast row: its clip, no impact of its own", cast_anim: CAST_ROW, flags: 0, impacts: 0, played: &[CAST_ROW], casting: true },
    ];
    for row in rows {
        let mut host = Recorded {
            clips: [(CAST_ROW, 1.0)].into_iter().collect(),
            step_ms: 1000,
            ..Recorded::default()
        };
        let (left, impacts, ..) = use_step(row.cast_anim, row.flags, false, &mut host, |_| {});
        let left = left.unwrap_or_else(|| panic!("{}: the use answers 1 and goes on", row.case));
        assert_eq!(impacts.len(), row.impacts, "{}", row.case);
        assert_eq!(host.played, row.played, "{}", row.case);
        assert_eq!(
            matches!(left.phase, CastPhase::Cast { .. }),
            row.casting,
            "{}",
            row.case
        );
    }
    let mut host = Recorded::default();
    let (_, impacts, caster, target) = use_step(0, 0, false, &mut host, |_| {});
    let [(to, e)] = impacts.as_slice() else {
        panic!("one impact: {impacts:?}");
    };
    assert_eq!(
        (*to, e.creator, e.target),
        (caster, caster, OBJECT_INVALID),
        "the caster's, from itself"
    );
    assert_eq!(e.data.objects(), [caster, OBJECT_INVALID, target]);
    assert_eq!(e.data.ints(), [1, RESULT], "the ability and the record's result");
    assert_eq!(
        e.data.get(crate::scripting::event_types::ability_cast_impact::AT),
        RECORD_POINT
    );
}

/// When a use plays its cast, the use-ability command shall immediately make it last the creature's step length less a
/// fifth, whatever the clip's length or whether one is loaded; a step of 0 leaves it no time. [sub-action 37 flag 3 at
/// 0x007A44AE, added for any row but 0 at 0x007A781A; AnimationStepLength 0x006957A0: 0x006957A6]
#[test]
fn a_cast_lasts_its_step_lengths_time_not_its_clips() {
    const CLIP_SECONDS: f32 = 5.0;
    const STEP_MS: i32 = 1267;
    const UNLOADED_ROW: i32 = 2017;
    struct Row {
        case: &'static str,
        cast_anim: i32,
        clip: Option<f32>,
        step_ms: i32,
        until: Option<f32>,
    }
    // 0x007A44AE takes a truncated fifth (253 ms) off the 1267 ms step.
    let wanted = 1.014;
    #[rustfmt::skip]
    let rows = [
        Row { case: "a clip of 5 s: the step's time", cast_anim: CAST_ROW, clip: Some(CLIP_SECONDS), step_ms: STEP_MS, until: Some(wanted) },
        Row { case: "no clip loaded: the step's time, no time of its own", cast_anim: UNLOADED_ROW, clip: None, step_ms: STEP_MS, until: Some(wanted) },
        Row { case: "a step of 0: done in the run that played it", cast_anim: CAST_ROW, clip: Some(CLIP_SECONDS), step_ms: 0, until: None },
    ];
    for row in rows {
        let mut host = Recorded {
            clips: row.clip.map(|seconds| (row.cast_anim, seconds)).into_iter().collect(),
            step_ms: row.step_ms,
            ..Recorded::default()
        };
        let (left, ..) = use_step(row.cast_anim, 0, false, &mut host, |_| {});
        match (left.expect("the use goes on").phase, row.until) {
            (CastPhase::Cast { until, .. }, Some(wanted)) => assert_eq!(until, wanted, "{}", row.case),
            (CastPhase::Done { .. }, None) => {}
            (_, _) => panic!("{}: another phase", row.case),
        }
    }
}

/// While a creature is out of the scene, the use-ability command shall hold its cast clip's impacts back by the time it
/// was away, and not the cast's end. [CCObject::DispatchAnimationEvents 0x0069A600; the use's step at 0x007A7440]
#[test]
fn a_casts_impacts_wait_for_the_creatures_return_and_its_end_does_not() {
    /// The seconds the creature was away since the use last ran.
    const AWAY: f64 = 0.5;
    let mut world = World::default();
    let phase = CastPhase::Cast {
        impacts: Impacts::at([1.0, 2.0]),
        until: 3.0,
        then: None,
    };
    let (caster, _, mut state) = casting(&mut world, phase);
    state.away = -AWAY;
    let mut host = Recorded {
        now: 1.4,
        ..Recorded::default()
    };
    let (left, _) = step_use(&mut world, None, state, &mut host, caster);
    assert!(
        impacts_queued(&mut world).is_empty(),
        "1.0 put back to 1.5: none due at 1.4"
    );
    let CastPhase::Cast { mut impacts, until, .. } = left.expect("the cast goes on").phase else {
        panic!("the use left its cast");
    };
    assert_eq!(impacts.due(2.6), 2, "both by 2.6 (1.5 and 2.5)");
    assert_eq!(until, 3.0, "the end is not put back");
}

/// When an ability's clip loads its projectile, the use shall make it with the use's target and start it with one of
/// the ten hooks drawn by `rand() % 10`, its attack record's result being 0; a target the load finds not active is made
/// none, its point where the target stands, and draws no hook. [CCCreature::OnAnimEventProjectileLoad 0x006B6F60, type
/// 0x19: the cast record moved, the attack record left; CProjectileManager::StartProjectile 0x00679B10: the cast
/// record's hook (+0x40) is only ever 0, PickTargetHook 0x006797D0]
#[test]
fn an_abilitys_projectile_draws_its_targets_hook_at_the_load() {
    use crate::game::cast::use_ability::LoadedShot;
    let phase = CastPhase::Cast {
        impacts: Impacts::at([10.0]),
        until: 20.0,
        then: None,
    };
    for active in [true, false] {
        let mut world = World::default();
        let (caster, target, mut state) = casting(&mut world, phase.clone());
        // A use with a projectile row: the load makes a projectile only for one (0x006B6F60).
        state.row.projectile = 5;
        state.load = Some(0.0);
        world.activity_mut(target).unwrap().deactivating = !active;
        let mut expected = *world.random();
        let mut host = Recorded {
            now: 1.0,
            ..Recorded::default()
        };
        let (left, _) = step_use(&mut world, None, state, &mut host, caster);
        let shot = left.expect("the cast goes on").shot;
        let want = if active {
            // The first rand() from seed 1 is 41. Entry 1 of the default table is hook 8 (0x00679840).
            expected.crt_rand();
            LoadedShot {
                target,
                point: Vec3::ZERO,
                hook: 8,
            }
        } else {
            LoadedShot {
                target: OBJECT_INVALID,
                point: Vec3::X,
                hook: 0,
            }
        };
        assert_eq!(shot, Some(want), "active {active}");
        assert_eq!(*world.random(), expected, "active {active}: one draw, or none");
    }
}

/// When a use's last sub-action is done, the use-ability command shall keep the command current, its body handed back
/// finished, and end it at the next update; steps finishing together run in one step. [StepCommands 0x0073D320;
/// RunCurrentCommand 0x0073CB60: 0x0073CC84; UseAbility 0x007A7440]
#[test]
fn a_use_whose_steps_are_over_stays_current_until_the_next_update() {
    struct Row {
        case: &'static str,
        phase: CastPhase,
        handed_back_finished: bool,
    }
    let over = CastPhase::Cast {
        impacts: Impacts::at(std::iter::empty()),
        until: 0.0,
        then: None,
    };
    #[rustfmt::skip]
    let rows = [
        Row { case: "a cast over: handed back finished", phase: over, handed_back_finished: true },
        Row { case: "a stance over, the cast with no time after it: both in one step", phase: CastPhase::Stance { until: 0.0 }, handed_back_finished: false },
    ];
    for row in rows {
        let mut world = World::default();
        let (caster, _, state) = casting(&mut world, row.phase);
        let mut host = Recorded::default();
        let (left, launched) = step_use(&mut world, None, state, &mut host, caster);
        let left = left.unwrap_or_else(|| panic!("{}: the use waits for the step's head", row.case));
        assert!(matches!(left.phase, CastPhase::Done { keep: None }), "{}", row.case);
        assert!(launched.is_none(), "{}", row.case);
        let current = world.orders(caster).unwrap().current.as_ref().map(|c| c.kind);
        assert_eq!(current, Some(USE_ABILITY), "{}", row.case);
        if row.handed_back_finished {
            assert_eq!(
                host.handed_back,
                Some(None),
                "{}: as the last sub-action is done",
                row.case
            );
        }
    }
}

/// While a use's sub-action answers 0, the use-ability command shall run none after it until it is done, in this order:
/// the stance linked in front, then the cast clip. [RunCurrentCommand 0x0073CB60: 0x0073CC9D; LinkSubAction 0x0073CF20
/// with front set, 0x0073CCD0; SetWeaponState at 0x007A763B]
#[test]
fn the_stance_runs_before_the_cast_clip_and_holds_it() {
    let mut world = World::default();
    let (caster, _, mut state) = casting(&mut world, CastPhase::Stance { until: 2.0 });
    state.row.cast_anim = CAST_ROW;
    let mut host = Recorded {
        now: 1.0,
        clips: [(CAST_ROW, 1.0)].into_iter().collect(),
        step_ms: 1000,
        ..Recorded::default()
    };
    let (left, launched) = step_use(&mut world, None, state, &mut host, caster);
    let left = left.expect("the stance goes on");
    assert!(
        matches!(left.phase, CastPhase::Stance { until } if until == 2.0),
        "held"
    );
    assert!(
        launched.is_none() && host.played.is_empty() && world.command_ends(caster).is_empty(),
        "nothing after it"
    );
    host.now = 2.0;
    let (left, _) = step_use(&mut world, None, left, &mut host, caster);
    assert_eq!(host.played, [CAST_ROW], "the cast clip once the stance is done");
    assert!(matches!(left.expect("the cast goes on").phase, CastPhase::Cast { .. }));
    let mut host = Recorded {
        now: 3.0,
        clips: [(CAST_ROW, 1.0)].into_iter().collect(),
        stance: Some(0.5),
        step_ms: 1000,
        ..Recorded::default()
    };
    let (left, ..) = use_step(CAST_ROW, 0, false, &mut host, |s| s.stance = Some(true));
    let CastPhase::Stance { until } = left.expect("the use goes on").phase else {
        panic!("the draw does not come first");
    };
    assert_eq!(until, 3.5, "the use's own draw, after CAST_START, before the clip");
    assert!(host.played.is_empty(), "the cast clip waits: {:?}", host.played);
}

#[test]
fn an_aims_events_shift_only_once_for_time_away() {
    let mut world = World::default();
    let phase = aimed((Some(1.0), Some(2.0), Some(3.0)));
    let (caster, _, mut state) = casting(&mut world, phase);
    state.away = -0.5;
    let mut host = aim_host(0.0);
    for now in [0.0, 0.25] {
        host.now = now;
        state = step_use(&mut world, None, state, &mut host, caster).0.unwrap();
        let (steps, rest) = aim_steps(&state.phase);
        assert_eq!(steps, (Some(1.5), Some(2.5), Some(3.5)));
        assert_eq!(rest, (AIM_IMPACT_AT + 0.5, false, AIM_UNTIL));
        assert!(matches!(state.phase, CastPhase::Aimed { wait: (0.0, 0.0), .. }));
    }
}

/// While an aimed use waits, the use-ability command shall run each step once when due, in this order: loop, Fire,
/// Withdraw, letting each go once run; the others keep their times. [LinkSubAction 0x0073CF20: push_back at
/// 0x0073CF42; SubActionPool::Release 0x0073C810: 0x0073C871..0x0073C8F9; RemoveSubAction 0x00745240]
#[test]
fn an_aims_steps_run_once_each_in_order_when_due() {
    type Steps = (Option<f32>, Option<f32>, Option<f32>);
    struct Row {
        case: &'static str,
        steps: Steps,
        runs: &'static [f32],
        played: &'static [i32],
        left: Steps,
    }
    const DUE: Steps = (Some(5.0), Some(1.0), Some(6.0));
    #[rustfmt::skip]
    let rows = [
        Row { case: "Fire due: run and let go, the others kept", steps: DUE, runs: &[1.5], played: &[FIRE], left: (Some(5.0), None, Some(6.0)) },
        Row { case: "Fire let go: not run again", steps: DUE, runs: &[1.5, 2.0], played: &[FIRE], left: (Some(5.0), None, Some(6.0)) },
        Row { case: "loop and Fire due together", steps: DUE, runs: &[5.5], played: &[AIM_LOOP, FIRE], left: (None, None, Some(6.0)) },
        Row { case: "both let go: neither again", steps: DUE, runs: &[5.5, 5.8], played: &[AIM_LOOP, FIRE], left: (None, None, Some(6.0)) },
        Row { case: "Withdraw at its own time", steps: DUE, runs: &[5.5, 6.5], played: &[AIM_LOOP, FIRE, WITHDRAW], left: (None, None, None) },
        Row { case: "all three due: in the order added", steps: (Some(1.0), Some(2.0), Some(3.0)), runs: &[5.0], played: &[AIM_LOOP, FIRE, WITHDRAW], left: (None, None, None) },
        Row { case: "no steps left: nothing", steps: (None, None, None), runs: &[5.0], played: &[], left: (None, None, None) },
    ];
    for row in rows {
        let mut world = World::default();
        let (caster, _, state) = casting(&mut world, aimed(row.steps));
        let mut host = aim_host(0.0);
        let mut left = Some(state);
        for &now in row.runs {
            host.now = now;
            let state = left.take().unwrap_or_else(|| panic!("{}: the use ended", row.case));
            left = step_use(&mut world, None, state, &mut host, caster).0;
        }
        assert_eq!(host.played, row.played, "{}", row.case);
        let phase = left.unwrap_or_else(|| panic!("{}: the use ended", row.case)).phase;
        let (steps, rest) = aim_steps(&phase);
        assert_eq!(steps, row.left, "{}", row.case);
        assert_eq!(
            rest,
            (AIM_IMPACT_AT, false, AIM_UNTIL),
            "{}: the impact and end kept",
            row.case
        );
    }
}

/// When an aimed use has seen its target, the use-ability command shall immediately play the Aim at its length over the
/// scripts' attack time above 0, else at 1; unseen, the cast clip. [QueueAimFireIfSeen 0x007A4DD0: JZ 0x007A4F77 at
/// 0x007A4E32, JLE at 0x007A4E7C, FIDIV at 0x007A4E95]
#[test]
fn an_aim_plays_for_the_scripts_attack_time() {
    struct Row {
        case: &'static str,
        duration: Option<f32>,
        seen: bool,
        aim: Option<(f32, f32)>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "an attack time of 2 s: half speed, 2 s", duration: Some(2.0), seen: true, aim: Some((0.5, AIM_BEGINS + 2.0)) },
        Row { case: "no attack time: its own length", duration: None, seen: true, aim: Some((1.0, AIM_BEGINS + AIM_SECONDS)) },
        Row { case: "an attack time of 0: its own length", duration: Some(0.0), seen: true, aim: Some((1.0, AIM_BEGINS + AIM_SECONDS)) },
        Row { case: "unseen: the cast clip, no Aim", duration: Some(2.0), seen: false, aim: None },
    ];
    for row in rows {
        let (phase, host) = aim(row.duration, Some(0.5), row.seen);
        match (phase, row.aim) {
            (CastPhase::Aimed { wait, .. }, Some((speed, until))) => {
                assert_eq!(host.speeds, [(AIM, speed)], "{}", row.case);
                assert_eq!(wait.0, until, "{}", row.case);
            }
            (CastPhase::Cast { .. }, None) => {
                assert_eq!(host.played, [CAST_ROW], "{}", row.case);
                assert_eq!(host.speeds, [(CAST_ROW, 1.0)], "{}", row.case);
            }
            (_, _) => panic!("{}: another phase", row.case),
        }
    }
}

/// When an aimed use has seen its target, the use-ability command shall queue its steps in this order: Aim, the aim's
/// wait with its loop, Fire at the wait's end, Withdraw after Fire's clip. [QueueAimFireIfSeen 0x007A4DD0: 0x007A4EB2,
/// 0x007A4F21, 0x007A4F6E]
#[test]
fn an_aimed_use_aims_then_waits_then_fires() {
    let (phase, host) = aim(None, Some(0.5), true);
    assert_eq!(host.played, [AIM]);
    let CastPhase::Aimed { wait, .. } = phase else {
        panic!("the use does not aim");
    };
    let aimed_until = AIM_BEGINS + AIM_SECONDS;
    assert_eq!(wait, (aimed_until, aimed_until + 0.5));
    let ((loop_at, fire_at, withdraw_at), _) = aim_steps(&phase);
    assert_eq!(loop_at, Some(wait.0));
    assert_eq!(fire_at, Some(wait.1));
    assert_eq!(withdraw_at, Some(wait.1 + FIRE_SECONDS));
}

/// TurnToObject (0x007A69E0) fails -1 for a missing object. The approach's -7 does not apply.
#[test]
fn proof_ability_turn_missing_target() {
    let mut w = World::default();
    let (c, t, mut state) = casting(&mut w, CastPhase::Approach);
    w.set_dead_for_test(c, false);
    w.destroy(t).unwrap();
    let result = rule(&mut w, |f| state.turn_run(&mut f.game, &mut Recorded::default(), c));
    assert_eq!(result, Answer::Failed(-1));
}

/// UseAbilityPending (0x007A83F0) sends COMMAND_PENDING with the stored target even if it has died.
#[test]
fn proof_ability_pending_after_target_death() {
    let (left, _, _, _) = first_conjure(CONJURE_ANIM, 1.0, 1.0, |w, c, state| {
        w.set_dead_for_test(c, false);
        w.set_dead_for_test(state.target, true);
        state.row.range = 1;
        state.row.target_type = crate::game::combat::ability::TARGET_HOSTILE;
    });
    assert_eq!(left.and_then(|s| s.conjuring()), Some(1));
}

/// UseAbilityStart (0x00743F50) and QueueAimFireIfSeen (0x007A4DD0) save the target's position for AimWait
/// (0x007A2410) to use if the object disappears.
#[test]
fn proof_ability_aim_wait_saved_vector() {
    let mut w = World::default();
    let mut phase = aimed((None, None, None));
    if let CastPhase::Aimed { wait, .. } = &mut phase {
        *wait = (0.0, 2.0);
    }
    let (c, t, mut state) = casting(&mut w, phase);
    state.row.flags = 1;
    state.aim_fire = true;
    state.vector = w.place(t).unwrap().position;
    state.point = -Vec3::X;
    w.destroy(t).unwrap();
    let mut host = Recorded {
        now: 1.0,
        orientation: Some(Vec3::X),
        ..Recorded::default()
    };
    let (answer, _) = rule(&mut w, |f| state.cast_run(&mut f.game, &mut host, c));
    assert_eq!(answer, Answer::GoingOn);
}

/// UseAbilityPending (0x007A83F0) clears flag 1 for aimed uses. UseAbility (0x007A7440) then skips the
/// instant impact even if the queued Aim and Fire animations have no nodes or events.
#[test]
fn proof_ability_missing_aim_does_not_hit() {
    let (_, impacts, ..) = use_step(0, 1, true, &mut Recorded::default(), |_| {});
    assert_eq!(impacts.len(), 0);
}

/// OnAnimEventProjectileLoad (0x006B6F60) creates and queues the projectile with the transferred cast
/// record before RaiseProjectileLaunched (0x006AFA40) looks up the front id.
#[test]
fn proof_ability_load_queues_held_projectile() {
    use crate::game::combat::ability::{Flight, TABLE_PROJECTILES};

    let mut w = World::default();
    let phase = CastPhase::Cast {
        impacts: Impacts::at([2.0]),
        until: 3.0,
        then: None,
    };
    let (c, t, mut state) = casting(&mut w, phase);
    let rows =
        TableRows::default()
            .int(abi_base::ID, "Projectile", 1, 5)
            .float(TABLE_PROJECTILES, "InitialSpeed", 5, 10.0);
    state.row.projectile = 5;
    state.flight = Some(Flight::read(&rows, 5).unwrap());
    state.load = Some(0.5);
    let record = CastRecord {
        ability: 1,
        target: t,
        ..CastRecord::RESET
    };
    with_cast_record(&mut w, c, record);
    let mut host = Recorded {
        now: 1.0,
        ..Recorded::default()
    };
    let (_, launched) = rule_with(&mut w, &rows, |f| state.cast_run(&mut f.game, &mut host, c));
    assert!(launched.is_none());
    assert_eq!(w.creature(c).unwrap().cast, CastRecord::RESET);
    let shots = w.loaded_shots(c).unwrap();
    assert_eq!(shots.queue.len(), 1);
    assert_eq!(w.projectile(shots.queue[0]).unwrap().ability, Some(record));
}

/// OnAnimEventProjectileLoad (0x006B6F60) stores the command point for an active target. GetDestination
/// (0x007E7120) uses that point when the object disappears between load and launch.
#[test]
fn proof_ability_lost_target_uses_projectile_point() {
    use crate::game::combat::ability::{Flight, TABLE_PROJECTILES};

    let mut w = World::default();
    let phase = CastPhase::Cast {
        impacts: Impacts::at([2.0]),
        until: 3.0,
        then: None,
    };
    let (c, t, mut state) = casting(&mut w, phase);
    let rows = TableRows::default()
        .int(abi_base::ID, "Projectile", 1, 5)
        .float(TABLE_PROJECTILES, "InitialSpeed", 5, 10.0)
        .float(TABLE_PROJECTILES, "TopSpeed", 5, 10.0);
    state.row.projectile = 5;
    state.flight = Some(Flight::read(&rows, 5).unwrap());
    state.load = Some(0.5);
    let mut host = Recorded {
        now: 1.0,
        ..Recorded::default()
    };
    rule_with(&mut w, &rows, |f| state.cast_run(&mut f.game, &mut host, c));
    assert_eq!(state.shot.unwrap().point, Vec3::ZERO);
    w.destroy(t).unwrap();
    host.now = 2.0;
    let (_, launched) = rule_with(&mut w, &rows, |f| state.cast_run(&mut f.game, &mut host, c));
    assert_eq!(launched.unwrap().to, Vec3::ZERO);
}

/// UseAbility (0x007A7440) with CastAnim 0 and flag 1 set queues the record's impact immediately.
/// Projectile selection belongs to OnAnimEventProjectileLoad (0x006B6F60), which has no clip to run here.
#[test]
fn proof_ability_instant_cast_ignores_projectile_row() {
    use crate::game::combat::ability::{Flight, TABLE_PROJECTILES};

    let mut w = World::default();
    let (c, t, mut state) = casting(&mut w, CastPhase::Approach);
    let rows = TableRows::default()
        .with(&SPELL_ROW)
        .int(abi_base::ID, "CastAnim", 1, 0)
        .int(abi_base::ID, "Projectile", 1, 5)
        .float(TABLE_PROJECTILES, "InitialSpeed", 5, 10.0)
        .float(TABLE_PROJECTILES, "TopSpeed", 5, 10.0);
    state.row = AbilityRow::read(&rows, 1).unwrap();
    state.flight = Some(Flight::read(&rows, state.row.projectile).unwrap());
    let record = CastRecord {
        ability: 1,
        target: t,
        ..CastRecord::RESET
    };
    with_cast_record(&mut w, c, record);
    let (_, shot) = rule_with(&mut w, &rows, |f| state.cast(&mut f.game, &mut Recorded::default(), c));
    assert_eq!((shot.is_some(), impacts_queued(&mut w).len()), (false, 1));
}

/// SetNextAnimationIfNotLooping (0x00A5F480) takes the non-looping cast's successor from TransitionTo.
/// OnAnimEventAnimationDone (0x00696C50) plays that row when the current animation ends.
#[test]
fn proof_ability_cast_follows_transition_to() {
    let mut w = World::default();
    let (c, _, mut state) = casting(&mut w, CastPhase::Stance { until: 0.0 });
    state.row.cast_anim = CAST_ROW;
    let rows = TableRows::default().int(crate::tables::anim_base::ID, "TransitionTo", CAST_ROW, 291);
    assert_eq!(crate::game::performing::row_transition(&rows, CAST_ROW), 291);
    let mut host = Recorded {
        clips: [(CAST_ROW, 1.0), (290, 0.5), (291, 0.5)].into_iter().collect(),
        step_ms: 1500,
        ..Recorded::default()
    };
    rule_with(&mut w, &rows, |f| state.cast_run(&mut f.game, &mut host, c));
    let CastPhase::Cast { then, .. } = state.phase else {
        panic!("the cast clip should be running");
    };
    assert_eq!(then.map(|(_, row, ..)| row), Some(291));
}

/// UseAbility (0x007A7440) queues 37 after CAST_START. Saving then must not
/// leave an 8 capable of charging the spell's cost or firing CAST_START again.
#[test]
fn a_saved_cast_keeps_only_the_animation_and_its_remaining_time() {
    use crate::game::carry_out::sub_actions::{Entry, SubAction, SubActionList, loaded};
    use crate::game::cast::use_ability::{UseAbility, UseStep};
    use crate::game::commands::{SUBACTION_ANIMATION, SUBACTION_CAST};
    let mut world = World::default();
    let phase = CastPhase::Cast {
        impacts: Impacts::at([0.4]),
        until: 1.0,
        then: None,
    };
    let (caster, _, mut state) = casting(&mut world, phase);
    state.row.cast_anim = CAST_ROW;
    let command = world.orders(caster).unwrap().current.as_ref().unwrap();
    let mut entry = Entry::new(
        SubAction::Use(Box::new(UseAbility {
            step: UseStep::Cast,
            casting: state,
        })),
        true,
    );
    entry.length_ms = 1000;
    entry.count(0, 470);
    let mut saved = SubActionList::of(vec![entry]).saved(command);
    assert_eq!(saved[0].kind, SUBACTION_ANIMATION);
    assert_eq!(saved[0].data.ints(), [CAST_ROW, 0, 0, 0]);
    assert_eq!(saved[0].data.flags(), [1, 0, 0, 1]);
    assert!(saved[0].data.objects().is_empty());
    let back = SubActionList::of(loaded(command, saved.clone()));
    assert_eq!(back.conjuring(), Some(1));
    assert_eq!(back.entries()[0].remaining_ms(), 530);
    assert!(matches!(&back.entries()[0].action, SubAction::PlayAnimation(play) if play.playing.phase() == Some(0)));

    // Older engine saves marked the already paid 8 with flag 0.
    saved[0].kind = SUBACTION_CAST;
    let old = loaded(command, saved);
    assert!(matches!(old[0].action, SubAction::CountedDown { .. }));
}

/// A pending visible shot survives a save, still starts the cast once, and leaves
/// just the remainder of the Aim, AimWait, Fire sequence on later saves.
#[test]
fn a_saved_aimed_ability_resumes_the_shot_at_its_current_step() {
    use crate::game::carry_out::sub_actions::{SubAction, SubActionList, loaded};
    use crate::game::carry_out::tests::{Bare, step_with_tables};
    use crate::game::cast::use_ability::UseAbility;

    let mut world = World::default();
    let (caster, target, mut state) = casting(&mut world, CastPhase::Approach);
    world.set_dead_for_test(caster, false);
    world.set_dead_for_test(target, false);
    world.creature_data_mut(caster).combat.set_aim_loop_duration(1.0);
    state.aim_fire = true;
    state.row.flags = 1;
    state.vector = RECORD_POINT;
    let command = world.orders(caster).unwrap().current.clone().unwrap();
    let queued = SubActionList::of(UseAbility::queued_by_pending(state).to_vec()).saved(&command);
    let kinds = |list: &[crate::game::commands::Subaction]| list.iter().map(|s| s.kind).collect::<Vec<_>>();
    assert_eq!(kinds(&queued), [7, 8, 37, 6, 37]);
    assert!(!queued[3].data.is_flag_set(0));
    assert_eq!(queued[3].data.objects(), [target]);
    assert_eq!(queued[3].data.vectors(), [RECORD_POINT]);

    let rows = TableRows::default().with(&SPELL_ROW).int(abi_base::ID, "Flags", 1, 1);
    let mut host = Bare::default();
    host.carrier.orientation = Some(Vec3::X);
    host.carrier.clips.extend([(AIM, 1.0), (FIRE, 1.0)]);
    // The conjure just finished. Run the restored 8 and its queued shot.
    world.orders_mut(caster).unwrap().sub_actions = SubActionList::of(loaded(&command, queued[1..].to_vec()));
    step_with_tables(&mut world, &mut host, caster, 0.0, Some(&rows));
    let list = &mut world.orders_mut(caster).unwrap().sub_actions;
    assert_eq!(list.entries().len(), 1);
    assert!(
        matches!(&list.entries()[0].action, SubAction::Use(step) if matches!(step.casting.phase, CastPhase::Aimed { .. }))
    );
    list.entries_mut()[0].spent_ms = 500;
    let aim = list.saved(&command);
    assert_eq!(kinds(&aim), [37, 6, 37]);
    assert_eq!(aim[0].data.ints()[0], AIM);
    assert_eq!((aim[0].elapsed_ms, aim[0].length_ms), (500, 1000));
    list.entries_mut()[0].spent_ms = 1250;
    let wait = list.saved(&command);
    assert_eq!(kinds(&wait), [6, 37]);
    assert_eq!((wait[0].elapsed_ms, wait[0].length_ms), (250, 1000));
    assert!(wait[0].data.is_flag_set(0));
    list.entries_mut()[0].spent_ms = 2000;
    let fire = list.saved(&command);
    assert_eq!(kinds(&fire), [37]);
    assert_eq!(fire[0].data.ints()[0], FIRE);
    assert_eq!((fire[0].elapsed_ms, fire[0].length_ms), (0, 1000));

    *list = SubActionList::of(loaded(&command, wait.clone()));
    assert_eq!(list.saved(&command), wait);
    world.creature_data_mut(caster).combat.set_aim_loop_duration(0.0);
    step_with_tables(&mut world, &mut host, caster, 0.05, Some(&rows));
    let list = &world.orders(caster).unwrap().sub_actions;
    assert_eq!(list.entries()[0].remaining_ms(), 700);
    assert_eq!(kinds(&list.saved(&command)), [6, 37]);
}

/// UseAbilityStart (0x00743F50) saves the ability at int 1 and the held effect at int 3.
/// A load resumes from the step data without running eligibility checks or creating another effect.
#[test]
fn a_saved_use_recovers_its_own_target_item_and_conjure() {
    use crate::game::carry_out::SubActionList;
    use crate::game::cast::use_ability::UseAbility;
    use crate::game::commands::CommandData;
    let mut world = World::default();
    let (caster, target, mut state) = casting(&mut world, CastPhase::Approach);
    state.ability = 1;
    state.row.ability_type = 2;
    state.row.conjure_anim = 63;
    state.conjure = 0.7;
    state.conjure_speed = 1.25;
    state.conjure_effect = 345;
    state.item = 789;
    state.stance = Some(false);
    state.vector = RECORD_POINT;
    let command = CommandData {
        kind: USE_ABILITY,
        ints: vec![91],
        ..Default::default()
    };
    let list = SubActionList::of(UseAbility::queued_by_pending(state).to_vec());
    let saved = list.saved(&command);
    for step in &saved {
        assert_eq!(step.data.ints(), [USE_ABILITY, 1, 16, 345, 700, 63, 2]);
        assert_eq!(step.data.objects(), [target, 789]);
        assert_eq!(step.data.vectors(), [RECORD_POINT]);
    }
    let rows = TableRows::default().with(&SPELL_ROW);
    let resumed = rule_with(&mut world, &rows, |f| {
        Casting::from_step(&mut f.game, caster, &command, &saved[0].data).unwrap()
    });
    assert_eq!((resumed.ability, resumed.target, resumed.item), (1, target, 789));
    assert_eq!(
        (resumed.conjure, resumed.conjure_effect, resumed.conjure_speed),
        (0.7, 345, 1.25)
    );
    assert_eq!(resumed.stance, Some(false));
}

/// AttackEnd asks for pause before a replacement command's PlayAnimation in the same frame.
/// Both calls must reach the renderer in order, including when the cast finishes in this step.
#[test]
fn a_cast_after_a_ranged_pause_uses_the_same_play_stream() {
    use crate::animation::play::{Played, played};
    use crate::animation::playing::{PAUSE, PlayingRows};
    use crate::game::performing::BLEND_CODE_FIFTH;

    for step_ms in [0, 1200] {
        let mut world = World::default();
        let (caster, _, mut state) = casting(&mut world, CastPhase::Stance { until: 0.0 });
        let holder = world.entity_of(caster).unwrap();
        world.ecs_mut().entity_mut(holder).insert(PlayingRows::default());
        state.row.cast_anim = CAST_ROW;
        let mut host = Recorded {
            clips: [(CAST_ROW, 1.2)].into_iter().collect(),
            step_ms,
            ..Recorded::default()
        };
        let tables = TableRows::default().int(crate::tables::anim_base::ID, "TransitionTo", CAST_ROW, 291);
        rule_with(&mut world, &tables, |f| {
            played(f.game.world, f.game.tables, caster, PAUSE, 1.0, BLEND_CODE_FIFTH, true);
            state.cast_run(&mut f.game, &mut host, caster);
        });
        let shown: Vec<_> = world
            .told_iter::<Played>()
            .filter(|p| p.object == caster)
            .map(|p| p.row)
            .collect();
        assert_eq!(shown, [PAUSE, CAST_ROW]);
        let rows = world.playing_rows(caster).unwrap();
        assert_eq!((rows.previous(), rows.current(), rows.next()), (PAUSE, CAST_ROW, 291));
    }
}
