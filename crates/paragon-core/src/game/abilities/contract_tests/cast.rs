//! The use-ability command's requirements: the use's sub-actions as its host plays them (game/cast/use_ability.rs): the
//! pending step, the use step and its impact, the stance and the cast clip, the aim, the sub-actions' release and
//! order, the use's end. The conjure's own are conjure.rs's.

use super::*;
use crate::game::carrier::recorded::Recorded;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::use_ability::{CastPhase, Casting};
use crate::game::commands::contract_tests::Stage;
use crate::game::commands::{SUBACTION_CONJURE, USE_ABILITY};
use crate::game::effects::projectiles::Phase;
use crate::game::swing::{AIM, FIRE};
use crate::scripting::events::EventData;
use crate::test_support::Tables;

mod clock;

// The use's host and its situations.

/// Fixture: the direct cast's row, the use's cast clip where it does not aim.
pub(super) const CAST_ROW: i32 = 246;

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
        let answer = state.cast(&mut f.game, host, caster, &mut 0);
        (!matches!(answer, Answer::Failed(_))).then_some(state)
    });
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
    assert!(matches!(left.phase, CastPhase::Conjure));
    assert_eq!(left.conjure, 0.5);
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
        duration: Option<i32>,
    }
    // 0x007A44AE takes a truncated fifth (253 ms) off the 1267 ms step.
    let wanted = 1014;
    #[rustfmt::skip]
    let rows = [
        Row { case: "a clip of 5 s: the step's time", cast_anim: CAST_ROW, clip: Some(CLIP_SECONDS), step_ms: STEP_MS, duration: Some(wanted) },
        Row { case: "no clip loaded: the step's time, no time of its own", cast_anim: UNLOADED_ROW, clip: None, step_ms: STEP_MS, duration: Some(wanted) },
        Row { case: "a step of 0: done in the run that played it", cast_anim: CAST_ROW, clip: Some(CLIP_SECONDS), step_ms: 0, duration: None },
    ];
    for row in rows {
        let mut host = Recorded {
            clips: row.clip.map(|seconds| (row.cast_anim, seconds)).into_iter().collect(),
            step_ms: row.step_ms,
            ..Recorded::default()
        };
        let mut world = World::default();
        let (caster, _, mut state) = casting(&mut world, CastPhase::Stance);
        state.row.cast_anim = row.cast_anim;
        let mut length_ms = 0;
        rule(&mut world, |f| {
            state.cast_run(&mut f.game, &mut host, caster, 0, &mut length_ms)
        });
        match (state.phase, row.duration) {
            (CastPhase::Cast { .. }, Some(wanted)) => assert_eq!(length_ms, wanted, "{}", row.case),
            (CastPhase::Done, None) => {}
            (_, _) => panic!("{}: another phase", row.case),
        }
    }
}

/// DispatchAnimationEvents (0x0069A600) drops marks for hidden creatures. The transition
/// waits for the scene clock, but the cast's command timer (0x007A7440) keeps running.
#[test]
fn a_casts_impacts_wait_for_the_creatures_return_and_its_end_does_not() {
    let (mut s, caster, record) = cast_on_stage();
    let phase = CastPhase::Cast { then: Some(291) };
    let id = s.w.orders(caster).unwrap().current.as_ref().unwrap().id;
    let mut state = use_state(id, record.ability, record.target, phase);
    let mut host = Recorded {
        now: 1.4,
        ..Recorded::default()
    };
    let mut length_ms = 3000;
    s.hide(caster);
    crate::world::objects::scene::tick_scene(&mut s.w, 0.5, 0.5);
    cast_mark(&mut s, caster, 7);
    assert!(impacts_queued(&mut s.w).is_empty());
    assert_eq!(s.w.creature_data(caster).cast, record);

    s.show(caster);
    let answer = rule(&mut s.w, |f| {
        state.cast_run(&mut f.game, &mut host, caster, 1400, &mut length_ms)
    });
    assert_eq!(answer, Answer::GoingOn);
    let CastPhase::Cast { then } = state.phase else {
        panic!("the use left its cast");
    };
    assert_eq!(then, Some(291));
    assert_eq!(length_ms, 3000);

    s.raise(caster, 7, "Left");
    s.raise(caster, 7, "Right");
    hand_out_cast_marks(&mut s);
    let hits = impacts_queued(&mut s.w);
    assert_eq!(hits.len(), 2, "no replay of the mark dropped while hidden");
    for (side, (to, event)) in [0, 1].into_iter().zip(hits) {
        assert_eq!((to, event.target), (caster, record.target));
        assert_eq!(
            event.data.ints(),
            [record.ability, record.resistance, record.hits + side, side]
        );
    }

    host.now = 3.0;
    let answer = rule(&mut s.w, |f| {
        state.cast_run(&mut f.game, &mut host, caster, 3000, &mut length_ms)
    });
    assert_eq!(answer, Answer::Done);
    assert_eq!(host.handed_back, Some(Some(291)));
    assert!(impacts_queued(&mut s.w).is_empty());
}

/// EndShared (0x00746900) resets the cast record before the next client pass.
#[test]
fn clearing_a_cast_before_dispatch_discards_its_pending_impact() {
    let (mut s, caster, _) = cast_on_stage();
    s.raise(caster, 7, "");
    s.w.clear_all_commands(&SPELL_ROW, caster);
    hand_out_cast_marks(&mut s);
    assert_eq!(s.w.creature_data(caster).cast, CastRecord::RESET);
    assert!(impacts_queued(&mut s.w).is_empty());
}

// Keep the command point distinct from the target's position and the cast record's impact point.
const COMMAND_POINT: Vec3 = Vec3::new(3.0, 4.0, 0.0);

fn projectile_rows(cast_anim: i32) -> TableRows {
    use crate::game::combat::ability::TABLE_PROJECTILES;
    TableRows::default()
        .int(abi_base::ID, "CastAnim", 1, cast_anim)
        .int(abi_base::ID, "Projectile", 1, 5)
        .int(abi_base::ID, "Crust_ID", 1, 2)
        .float(TABLE_PROJECTILES, "InitialSpeed", 5, 10.0)
        .float(TABLE_PROJECTILES, "TopSpeed", 5, 10.0)
        .with(&SPELL_ROW)
}

fn cast_on_stage() -> (Stage, u32, CastRecord) {
    let mut s = Stage::new();
    let caster = s.creature(Vec3::ZERO);
    let target = s.creature(Vec3::X);
    s.show(caster);
    s.w.orders_mut(caster).unwrap().current = Some(CommandData {
        kind: USE_ABILITY,
        ints: vec![1],
        objects: vec![target],
        vectors: vec![COMMAND_POINT],
        ..Default::default()
    });
    let record = CastRecord {
        ability: 1,
        target,
        point: RECORD_POINT,
        ..CastRecord::RESET
    };
    with_cast_record(&mut s.w, caster, record);
    (s, caster, record)
}

fn cast_mark(s: &mut Stage, caster: u32, event: u32) {
    s.raise(caster, event, "");
    hand_out_cast_marks(s);
}

fn hand_out_cast_marks(s: &mut Stage) {
    let rows = projectile_rows(CAST_ROW);
    crate::animation::clip_events::hand_out_clip_events(
        &mut crate::game::Game::new(&mut s.w, &rows, None),
        &mut s.heard,
    );
}

/// OnAnimEventProjectileLoad (0x006B6F60) hands StartProjectile (0x00679B10) an active
/// target for a hook draw, or only the inactive target's position.
#[test]
fn an_abilitys_projectile_draws_its_targets_hook_at_the_load() {
    for active in [true, false] {
        let (mut s, caster, record) = cast_on_stage();
        s.w.activity_mut(record.target).unwrap().deactivating = !active;
        s.w.random_mut().crt_srand(1);
        let mut expected = *s.w.random();
        cast_mark(&mut s, caster, 9);
        let id = s.w.loaded_shots(caster).unwrap().queue[0];
        let shot = s.w.projectile(id).unwrap();
        let want = if active {
            // Seed 1 gives 41. Entry 1 of the default table is hook 8 (0x00679840).
            assert_eq!(expected.crt_rand(), 41);
            (record.target, COMMAND_POINT, 8)
        } else {
            (OBJECT_INVALID, Vec3::X, 0)
        };
        assert_eq!((shot.target, shot.point, shot.hook), want, "active {active}");
        assert_eq!(*s.w.random(), expected, "active {active}: one draw, or none");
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
    let over = CastPhase::Cast { then: None };
    #[rustfmt::skip]
    let rows = [
        Row { case: "a cast over: handed back finished", phase: over, handed_back_finished: true },
        Row { case: "a stance over, the cast with no time after it: both in one step", phase: CastPhase::Stance, handed_back_finished: false },
    ];
    for row in rows {
        let mut world = World::default();
        let (caster, _, state) = casting(&mut world, row.phase);
        let mut host = Recorded::default();
        let left = step_use(&mut world, None, state, &mut host, caster);
        let left = left.unwrap_or_else(|| panic!("{}: the use waits for the step's head", row.case));
        assert!(matches!(left.phase, CastPhase::Done), "{}", row.case);
        assert!(
            world.ids().into_iter().all(|id| world.projectile(id).is_none()),
            "{}",
            row.case
        );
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
    use crate::game::carry_out::sub_actions::{Entry, SUBACTION_DRAW_OR_SHEATHE, SubAction, SubActionList};
    use crate::game::carry_out::tests::{Bare, step_with_tables};
    use crate::game::cast::use_ability::{UseAbility, UseStep};
    use crate::game::commands::SUBACTION_ANIMATION;

    let mut world = World::default();
    let (caster, target, mut state) = casting(&mut world, CastPhase::Approach);
    world.set_dead_for_test(caster, false);
    world.set_dead_for_test(target, false);
    state.row.cast_anim = CAST_ROW;
    state.stance = Some(true);
    let cast = UseAbility {
        step: UseStep::Cast,
        casting: state,
    };
    world.orders_mut(caster).unwrap().sub_actions =
        SubActionList::of(vec![Entry::new(SubAction::Use(Box::new(cast)), true)]);
    let mut host = Bare::default();
    host.carrier.stance = Some(0.5);
    host.carrier.clips.insert(CAST_ROW, 1.0);
    host.carrier.step_ms = 1000;
    let rows = TableRows::default()
        .int(abi_base::ID, "CastAnim", 1, CAST_ROW)
        .with(&SPELL_ROW);
    step_with_tables(&mut world, &mut host, caster, 3.0, Some(&rows));
    step_with_tables(&mut world, &mut host, caster, 3.25, Some(&rows));
    let (_, _, steps) = world.saved_commands(caster, &|_, _| None);
    let [draw, play] = steps.as_deref().unwrap() else {
        panic!("draw then cast")
    };
    assert_eq!(
        (draw.kind, draw.elapsed_ms, draw.length_ms),
        (SUBACTION_DRAW_OR_SHEATHE, 250, 500)
    );
    assert_eq!(draw.data.ints(), [1]);
    assert!(draw.data.flags().is_empty());
    assert_eq!(
        (play.kind, play.elapsed_ms, play.length_ms),
        (SUBACTION_ANIMATION, 0, 0)
    );
    assert!(!play.data.is_flag_set(0));
    assert!(host.carrier.played.is_empty());

    // The draw uses the last millisecond of this update, so the cast starts on the next one.
    step_with_tables(&mut world, &mut host, caster, 3.5, Some(&rows));
    assert!(host.carrier.played.is_empty());
    step_with_tables(&mut world, &mut host, caster, 3.75, Some(&rows));
    assert_eq!(host.carrier.played, [CAST_ROW]);
    let (_, _, steps) = world.saved_commands(caster, &|_, _| None);
    let [play] = steps.as_deref().unwrap() else {
        panic!("only the cast")
    };
    assert_eq!(
        (play.kind, play.elapsed_ms, play.length_ms),
        (SUBACTION_ANIMATION, 0, 800)
    );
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
    let cast = left.unwrap();
    assert!(matches!(cast.phase, CastPhase::Conjure));
    assert_eq!(cast.ability, 1);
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
    let (mut s, caster, record) = cast_on_stage();
    cast_mark(&mut s, caster, 9);
    assert_eq!(s.w.creature_data(caster).cast, CastRecord::RESET);
    let shots = s.w.loaded_shots(caster).unwrap();
    assert_eq!(shots.queue.len(), 1);
    let shot = s.w.projectile(shots.queue[0]).unwrap();
    assert_eq!((shot.phase, shot.kind, shot.caster_hook), (Phase::Held, 5, 2));
    assert_eq!(shot.ability, Some(record));
    assert!(!shot.from_ammunition);
}

/// OnAnimEventProjectileLoad (0x006B6F60) stores the command point for an active target.
/// GetDestination (0x007E7120) uses it if the target disappears before release.
#[test]
fn proof_ability_lost_target_uses_projectile_point() {
    use crate::game::cast::get_destination;

    let (mut s, caster, record) = cast_on_stage();
    cast_mark(&mut s, caster, 9);
    let id = s.w.loaded_shots(caster).unwrap().queue[0];
    let held = s.w.projectile(id).unwrap();
    assert_eq!((held.target, held.point), (record.target, COMMAND_POINT));
    let mut hook = held.hook;
    assert_eq!(get_destination(&s.w, held.target, &mut hook, held.point), Vec3::X);
    s.w.destroy(record.target).unwrap();
    cast_mark(&mut s, caster, 10);
    assert!(s.w.loaded_shots(caster).unwrap().queue.is_empty());
    let shot = s.w.projectile(id).unwrap();
    assert_eq!(shot.phase, Phase::Flying);
    assert_eq!(shot.ability, Some(record));
    let mut hook = shot.hook;
    assert_eq!(get_destination(&s.w, shot.target, &mut hook, shot.point), COMMAND_POINT);
}

/// UseAbility (0x007A7440) with CastAnim 0 and flag 1 set queues the record's impact immediately.
/// Projectile selection belongs to OnAnimEventProjectileLoad (0x006B6F60), which has no clip to run here.
#[test]
fn proof_ability_instant_cast_ignores_projectile_row() {
    let mut w = World::default();
    let (c, t, mut state) = casting(&mut w, CastPhase::Approach);
    let rows = projectile_rows(0);
    state.row = AbilityRow::read(&rows, 1).unwrap();
    let record = CastRecord {
        ability: 1,
        target: t,
        ..CastRecord::RESET
    };
    with_cast_record(&mut w, c, record);
    let answer = rule_with(&mut w, &rows, |f| {
        state.cast(&mut f.game, &mut Recorded::default(), c, &mut 0)
    });
    assert_eq!(answer, Answer::Done);
    assert!(w.ids().into_iter().all(|id| w.projectile(id).is_none()));
    assert_eq!(impacts_queued(&mut w).len(), 1);
}

/// SetNextAnimationIfNotLooping (0x00A5F480) takes the non-looping cast's successor from TransitionTo.
/// OnAnimEventAnimationDone (0x00696C50) plays that row when the current animation ends.
#[test]
fn proof_ability_cast_follows_transition_to() {
    let mut w = World::default();
    let (c, _, mut state) = casting(&mut w, CastPhase::Stance);
    state.row.cast_anim = CAST_ROW;
    let rows = TableRows::default().int(crate::tables::anim_base::ID, "TransitionTo", CAST_ROW, 291);
    assert_eq!(crate::game::performing::row_transition(&rows, CAST_ROW), 291);
    let mut host = Recorded {
        clips: [(CAST_ROW, 1.0), (290, 0.5), (291, 0.5)].into_iter().collect(),
        step_ms: 1500,
        ..Recorded::default()
    };
    rule_with(&mut w, &rows, |f| state.cast_run(&mut f.game, &mut host, c, 0, &mut 0));
    let CastPhase::Cast { then } = state.phase else {
        panic!("the cast clip should be running");
    };
    assert_eq!(then, Some(291));
}

/// UseAbility (0x007A7440) queues 37 after CAST_START. Saving then must not
/// leave an 8 capable of charging the spell's cost or firing CAST_START again.
#[test]
fn a_saved_cast_keeps_only_the_animation_and_its_remaining_time() {
    use crate::game::carry_out::sub_actions::{Entry, SubAction, SubActionList, loaded};
    use crate::game::cast::use_ability::{UseAbility, UseStep};
    use crate::game::commands::{SUBACTION_ANIMATION, SUBACTION_CAST};
    let mut world = World::default();
    let phase = CastPhase::Cast { then: None };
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
    assert_eq!(back.front_type(), Some(SUBACTION_ANIMATION));
    assert_eq!(back.entries()[0].remaining_ms(), 530);
    assert!(matches!(&back.entries()[0].action, SubAction::PlayAnimation(play) if play.playing.phase() == Some(0)));

    // Older engine saves marked the already paid 8 with flag 0.
    saved[0].kind = SUBACTION_CAST;
    let old = loaded(command, saved);
    assert!(matches!(old[0].action, SubAction::CountedDown { .. }));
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
        Casting::from_step(&f.game, caster, &command, &saved[0].data).unwrap()
    });
    assert_eq!((resumed.ability, resumed.target, resumed.item), (1, target, 789));
    assert_eq!(
        (resumed.conjure, resumed.conjure_effect, resumed.conjure_speed),
        (0.7, 345, 1.25)
    );
    assert_eq!(resumed.stance, Some(false));
}
