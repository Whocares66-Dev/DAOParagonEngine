//! The animation controllers' contract, asked at the area's boundary: what a player, a script or a save sees of the
//! parts of a body no command chose: the movement's start, loops, stop and turn, a clip's own motion, where the body
//! looks, and the tie of a two-body animation. One test a property of the page's part 5, each naming the exe functions
//! it stands on.
//!
//! Exact properties (a row, a mode, a choice, tied or not) are compared exactly; weights, rates, scales and places,
//! continuous values, to a tolerance.

use crate::ai::movement::anim_controller::Mode;
use crate::ai::movement::frame_step::{Frame, StopClip};
use crate::ai::movement::frame_update::MovementAnimation;
use crate::ai::movement::motion::{Lean, run_blend, update_motion_weights};
use crate::ai::movement::movement_controller::{MovementController, StandingTurn};
use crate::ai::movement::root_motion::{GobClip, RootMotion};
use crate::ai::movement::transition::{
    AnimMode, EndsIn, Held, Kind, LoopWeights, MOVEMENT_ANIMATION, NoMotion, RUN_LOOP_ROWS, START_BACKWARD_ROW,
    WALK_LOOP_ROWS, end_transition, enter_idle, restarts_start, start_row, start_translation_scale,
    stop_translation_scale, takes_set_transition, turn_rate, turn_row, turn_yaw_scale, update_no_motion,
};
use crate::ai::movement::{Motion, MoveFlags, MoveInput, is_run_speed, move_rate};
use crate::animation::look_at::{
    Aim, Glance, Globals, LookStep, Mode as LookMode, PartConfig, Parts, Switches, pick, update_look_at,
};
use crate::animation::sync_align::{self, HOOK_ID, REVERSE_RATE, VICTIM_ATTACH_EVENT};
use crate::math::{Quat, Vec2, Vec3};
use crate::random::Randoms;
use crate::test_support::{creature, world};

/// A tolerance for the continuous values.
const NEAR: f32 = 1e-4;

/// Property 1, setting off (`EnterStart` 0x00A6AE30, `PlayTransition` 0x00A6A300, `EndTransition` 0x00A6BF70): the
/// start row by the angle between the way and the facing, its side and the gait, at the thresholds too; its turn scaled
/// by the angle over 90 or 180 and its travel shortened to the distance left; a move backwards starts with row 86; with
/// no start clip the loops play at once. Exact: the rows and the mode. Tolerance: the scales.
#[test]
fn a_creature_sets_off_with_the_start_its_way_chooses_or_the_loops() {
    // (angle, left, running) -> row, the angle's scale.
    let cases = [
        ("straight ahead, a walk", 44.9, false, false, 85, 1.0),
        ("straight ahead, a run", 0.0, false, true, 84, 1.0),
        ("a quarter turn right, a run", 45.0, false, true, 91, 45.0 / 90.0),
        ("a quarter turn left, a run", 90.0, true, true, 92, 1.0),
        ("a quarter turn right, a walk", 157.4, false, false, 93, 157.4 / 90.0),
        ("a quarter turn left, a walk", 120.0, true, false, 94, 120.0 / 90.0),
        ("about right, a run", 157.5, false, true, 87, 157.5 / 180.0),
        ("about left, a run", 180.0, true, true, 88, 1.0),
        ("about right, a walk", 170.0, false, false, 89, 170.0 / 180.0),
        ("about left, a walk", 160.0, true, false, 90, 160.0 / 180.0),
    ];
    for (case, angle, left, running, row, scale) in cases {
        let (got, yaw_scale) = start_row(angle, left, running);
        assert_eq!(got, row, "{case}");
        assert!((yaw_scale - scale).abs() < NEAR, "{case}: {yaw_scale}");
    }
    // The run's start is chosen at the run speed less 1e-6 (`IsRunSpeed` 0x00A69C70).
    assert!(is_run_speed(5.0, 5.0) && !is_run_speed(4.9, 5.0));
    // The travel shortened to the distance left, never lengthened.
    assert!((start_translation_scale(0.5, 2.0) - 0.25).abs() < NEAR);
    assert_eq!(start_translation_scale(3.0, 2.0), 1.0);
    assert_eq!(start_translation_scale(0.0, 2.0), 1.0);

    // A way behind the desired facing is a move backwards (the move flags' bit 2): row 86.
    let mut backward = MovementController::<()> {
        speed: 1.0,
        move_dir: Vec2::new(0.0, -1.0),
        desired_facing: Vec3::Y,
        ..Default::default()
    };
    assert_eq!(backward.start_clip(false).map(|s| s.0), Some(START_BACKWARD_ROW));
    backward.speed = 0.0;
    assert_eq!(backward.start_clip(false), None, "no speed: no motion bit, no start");

    // No start clip (strafing, the combat tree, a missing row): the loops at once, in the same update.
    let mut w = walker_to(Vec3::new(0.0, 5.0, 0.0));
    let mut clips = Stage::default();
    w.set_off();
    w.set_state(Motion::Idle);
    update(&mut w, Vec3::ZERO, &mut clips);
    assert_eq!(w.anim.mode(), &Mode::Motion);
    assert_eq!(w.motion, Motion::Moving);
}

/// Property 2, stopping and turning (`EnterStop` 0x00A6AD50, `EnterTurnInPlace` 0x00A6AFF0, `UpdateNoMotion`
/// 0x00A6BCC0): a stop's travel is scaled to the distance left, a quarter of it at least, whole for a negative
/// distance; with no stop clip named the stop is the pause at once. A standing turn over 30 degrees plays row 61 to the
/// left or 59 to the right, at most at 1.3, its turn made the angle; at 30 degrees or under no clip. Exact: the rows,
/// clip or none. Tolerance: the scales and the rate.
#[test]
fn a_stop_scales_its_clip_to_the_way_left_and_a_turn_over_30_degrees_plays_a_clip() {
    assert!((stop_translation_scale(1.0, 2.0) - 0.5).abs() < NEAR);
    assert_eq!(stop_translation_scale(0.1, 2.0), 0.25, "the floor");
    assert_eq!(stop_translation_scale(0.0, 2.0), 0.25, "nothing left is scaled");
    assert_eq!(stop_translation_scale(-1.0, 2.0), 1.0, "less than nothing: whole");

    assert_eq!(turn_row(30.0, true), None);
    assert_eq!(turn_row(30.1, true), Some(61));
    assert_eq!(turn_row(90.0, false), Some(59));
    // A 1 s clip made to last angle / 120 seconds, at most 1.3.
    assert!((turn_rate(1000, 120.0, false) - 1.0).abs() < NEAR);
    assert_eq!(turn_rate(1000, 60.0, false), 1.3);
    assert!((turn_yaw_scale(45.0, -90.0) - 0.5).abs() < NEAR);

    // A run stopping with no stop clip named: no clip, the pause.
    let mut w = walker_to(Vec3::new(0.0, 0.05, 0.0));
    w.set_off();
    w.anim.set_mode(Mode::Motion);
    let mut clips = Stage::default();
    update(&mut w, Vec3::ZERO, &mut clips);
    assert_eq!((w.motion, w.anim.mode()), (Motion::Idle, &Mode::Idle));
    assert_eq!(clips.stops.len(), 1);
}

/// Property 3, a transition's end and the playing row (`EndTransition` 0x00A6BF70, `OnEnterMotionMode` 0x00A6A830,
/// `EnterIdle` 0x00A6ABF0, `UpdateMotion` 0x00A6BD80, `OnAnimEvent` 0x00A6BFA0): a start ends in the loops, a stop or a
/// turn in the pause; the loops are the movement tree's row 0, and the pause takes row 1 over it; a locked start is not
/// cut by the stop; a walk's start under 250 ms old is begun again for a run; event 25 from a loop names the stop only
/// in the loops and only while that loop is the heavier, from any other clip always. Exact: all of it.
#[test]
fn a_transition_ends_in_its_mode_and_the_loops_name_their_stop_only_while_they_weigh_most() {
    assert_eq!(end_transition(Kind::Start), EndsIn::Motion);
    assert_eq!(end_transition(Kind::Stop), EndsIn::Idle);
    assert_eq!(end_transition(Kind::Turn), EndsIn::Idle);
    assert_eq!(MOVEMENT_ANIMATION, 0);
    assert_eq!(enter_idle(MOVEMENT_ANIMATION).map(|p| (p.row, p.next)), Some((1, 1)));
    assert_eq!(enter_idle(601), None, "a row a command plays is left");

    let start = AnimMode::Transition(Kind::Start);
    assert_eq!(
        update_no_motion(start, Motion::Stopping, false, false, false),
        NoMotion::Stop
    );
    assert_eq!(
        update_no_motion(start, Motion::Stopping, false, false, true),
        NoMotion::Stay,
        "locked"
    );

    assert!(restarts_start(249, 2.0, 5.0, 5.0));
    assert!(!restarts_start(250, 2.0, 5.0, 5.0), "a quarter second old");
    assert!(!restarts_start(100, 5.0, 5.0, 5.0), "a run's start already");

    let run_heavier = LoopWeights {
        run: 0.8,
        walk: 0.2,
        forward: 1.0,
        backward: 0.0,
    };
    let walk_heavier = LoopWeights {
        run: 0.2,
        walk: 0.8,
        ..run_heavier
    };
    let backward_walk = LoopWeights {
        forward: 0.0,
        backward: 1.0,
        ..walk_heavier
    };
    let (run, walk, other) = (RUN_LOOP_ROWS[0], WALK_LOOP_ROWS[0], 84);
    let cases = [
        (
            "a run loop, the run heavier, in the loops",
            run,
            true,
            run_heavier,
            true,
        ),
        ("a run loop, the walk heavier", run, true, walk_heavier, false),
        ("a run loop out of the loops", run, false, run_heavier, false),
        ("a walk loop, the walk heavier", walk, true, walk_heavier, true),
        ("a walk loop going backward", walk, true, backward_walk, false),
        ("a start's event, anywhere", other, false, LoopWeights::default(), true),
    ];
    for (case, raising, in_loops, weights, takes) in cases {
        assert_eq!(takes_set_transition(raising, in_loops, weights), takes, "{case}");
    }
}

/// Property 4, the loops (`UpdateMotionWeights` 0x00A6B7A0, `ComputeRunBlend` 0x00A69B50, `SetRunLeanWeights`
/// 0x00A69BD0, `UpdateStrafeWeights` 0x00A6B9B0, `ComputePlayRate` 0x00A6AA70): the run's weight is the speed over the
/// run speed past the walk speed (1 in combat, 0 backward), the walk the rest; the straight leaves 1 - |lean| and the
/// lean on its side; a strafe's straight share (90 - a) / 90 forward, none from 89 to 91; one rate for every leaf.
/// Tolerance: weights and rates. Exact: which side of each threshold.
#[test]
fn the_loops_are_weighed_by_speed_and_lean_and_play_at_one_rate() {
    assert_eq!(run_blend(1.5, 2.0, 5.0, false, false), 0.0, "at a walk");
    assert!((run_blend(4.0, 2.0, 5.0, false, false) - 0.8).abs() < NEAR);
    assert_eq!(run_blend(4.0, 2.0, 5.0, true, false), 1.0, "in combat");
    assert_eq!(run_blend(4.0, 2.0, 5.0, false, true), 0.0, "backward");

    let turning_left = MoveFlags {
        forward: true,
        turn_left: true,
        ..MoveFlags::NONE
    };
    let set = update_motion_weights(&turning_left, false, 4.0, 2.0, 5.0, || -0.25);
    assert_eq!(set.run_forward, Some(0.75));
    assert_eq!(set.walk_forward, Some(0.75));
    assert_eq!(set.run_lean, Some((0.25, 0.0)));
    assert!((set.walk - (1.0 - set.run)).abs() < NEAR);
    assert_eq!(Lean::weights(0.25), (0.75, 0.0, 0.25));

    let ahead = crate::ai::strafe::weights(crate::ai::strafe::strafe(45.0, 1.0));
    assert!((ahead[0] - 0.5).abs() < NEAR, "{ahead:?}");
    let across = crate::ai::strafe::weights(crate::ai::strafe::strafe(90.0, 1.0));
    assert_eq!(
        (across[0], across[3]),
        (0.0, 0.0),
        "neither straight leaf from 89 to 91"
    );

    // Walk 2 m/s over a 1.6 m/s clip, run 5 over 4: the walk's ratio below, the run's above, the line between.
    let (walk, run) = ((2.0, 1.6), (5.0, 4.0));
    assert!((move_rate(1.0, walk, run) - 1.0 / 1.6).abs() < NEAR);
    assert!((move_rate(5.0, walk, run) - 5.0 / 4.0).abs() < NEAR);
    let middle = move_rate(3.5, walk, run);
    assert!(
        (middle - (2.0 / 1.6 + 0.5 * (5.0 / 4.0 - 2.0 / 1.6))).abs() < NEAR,
        "{middle}"
    );
}

/// Property 5, a clip's own motion (`RootMotion::Update` 0x00A65ED0, `AnimBase::SetAnimationPaused` 0x00A5D820,
/// `CCCreature::UpdateMovement` 0x006BB890): the creature stands at its place at the play plus the clip's translation
/// at t, turned by its facing and scaled; t goes on by trunc(ms x rate x the pause factor), so a paused animation's
/// clip and its root motion stand still together and a step under 1 ms moves nothing; at the clip's length the record
/// lets go. Exact: t, held or not, moved or not. Tolerance: the place.
#[test]
fn a_clips_root_motion_carries_the_creature_and_stops_while_its_animation_is_paused() {
    let from = Vec3::new(1.0, 2.0, 0.0);
    let mut motion = RootMotion::start(Straight, from, Vec3::Y, 2.0, 1.0, 1.0);
    let place = motion.update(100).and_then(|p| p.place).expect("a place");
    assert!(
        (place - Vec3::new(1.0, 2.2, 0.0)).length() < NEAR,
        "{place:?}: 0.1 m of clip, scaled by 2"
    );

    motion.set_paused(true);
    assert_eq!(motion.update(100), None, "paused: no step");
    motion.set_paused(false);
    assert_eq!(motion.update(0), None, "under a millisecond: nothing");
    assert!(motion.is_root_motion_clip_held());

    let end = motion.update(1000).expect("the end");
    assert!(end.ended && !motion.is_root_motion_clip_held());
}

/// Property 6, targets (`RootMotion::Update` 0x00A65ED0, `StartRootMotionLunge` 0x006A3C50, `ClearRootMotionFlags`
/// 0x006A3CD0, `RootMotion::Reset` 0x00A65CF0): before its end time a target place is eased toward by min(1, ms / (E -
/// t)) of what is left, the frame's own ms over the time left once t has gone on by the frame's step; a swing's lunge
/// holds no clip and eases to its target over 500 ms; a reset with no clip held does nothing; cleared flags stop the
/// ease. Exact: what runs. Tolerance: the eased place.
#[test]
fn a_target_is_eased_toward_by_the_frames_share_of_the_time_left_and_a_lunge_runs_without_a_clip() {
    let target = Vec3::new(0.0, 0.0, 0.0);
    let from = Vec3::new(1.0, 0.0, 0.0);
    let mut lunge = RootMotion::<Straight>::lunge(from, Vec3::Y, target, 500, 1.0);
    assert!(lunge.runs() && !lunge.is_root_motion_clip_held());
    let place = lunge.update(100).and_then(|p| p.place).expect("eased");
    assert!(
        (place.x - 0.75).abs() < NEAR,
        "{place:?}: 100 ms of the 400 left after the step"
    );
    lunge.reset();
    assert!(lunge.runs(), "a reset with no clip held does nothing");
    lunge.clear_root_motion_flags();
    assert!(!lunge.runs(), "its flags cleared, it stops");

    // A placement eased in the frame's own ms whatever the play's rate: at half rate t goes on 50 ms, and the 100 ms of
    // the frame are two thirds of the 150 left.
    let mut placed = RootMotion::start(Straight, from, Vec3::Y, 0.0, 1.0, 0.5).placed(Some(target), None, 200);
    let place = placed.update(100).and_then(|p| p.place).expect("a place");
    assert!((place.x - 1.0 / 3.0).abs() < NEAR, "{place:?}");
}

/// Property 7, where it looks (`LookAt::Update` 0x006CAD80, `InitializeLookAtThresholds` 0x006C9E80): the first slot
/// that exists, is within its range and in front of the eyes is the target, in the order attack target, conversation,
/// cursor, glance; the controlled creature never glances; another starts glancing at the player on a roll below the
/// chance; a dead creature's look-at does nothing. Exact: the choice.
#[test]
fn it_looks_at_the_first_slot_near_and_in_front_and_only_others_glance() {
    const PLAYER: u32 = 7;

    let eye = Vec3::ZERO;
    let limits = Globals::shipped().slot_limits();
    let behind = Some(Vec3::new(0.0, -2.0, 0.0));
    let ahead = Some(Vec3::new(0.0, 2.0, 0.0));
    let far_glance = Some(Vec3::new(0.0, 6.0, 0.0));
    assert_eq!(
        pick(eye, Vec3::Y, [behind, ahead, None, None], limits),
        ahead,
        "behind is passed over"
    );
    assert_eq!(
        pick(eye, Vec3::Y, [ahead, behind, None, None], limits),
        ahead,
        "the attack target first"
    );
    assert_eq!(
        pick(eye, Vec3::Y, [None, None, None, far_glance], limits),
        None,
        "the glance within 5 m"
    );

    let mut rng = Randoms::default();
    let mut controlled = Glance {
        target: Some(PLAYER),
        ..Glance::default()
    };
    controlled.decide(0.1, true, PLAYER, &Globals::shipped(), &mut rng);
    assert_eq!(controlled.target, None, "the controlled creature never glances");
    let always = Globals {
        percent_player: 100.0,
        ..Globals::shipped()
    };
    let mut other = Glance::default();
    other.decide(0.1, false, PLAYER, &always, &mut rng);
    assert_eq!(other.target, Some(PLAYER));

    assert_eq!(update_look_at(true, true, false, false, false), LookStep::Hold, "dead");
    assert_eq!(update_look_at(true, false, false, false, false), LookStep::Run);
}

/// Property 8, how it turns and when it stops (`PartLookAtController::Update` 0x007F53E0, `LookAt::Apply` 0x006CA990,
/// `LookAt::Disable` 0x006C9E60, `ResetToNeutral` 0x006CAB90, `SetCombatTrees` 0x006A7F30): the body, then the head,
/// then the eyes take their share, a part off sending nothing on; each part's pose is three weights summing to 1;
/// disabled it returns, and once nothing is left it is off; a reset to neutral restarts an automatic look-at; in combat
/// the eyes and head are off. Exact: the state. Tolerance: the weights.
#[test]
fn the_parts_share_the_turn_body_head_eyes_and_a_returning_look_at_ends_off() {
    let mut parts = Parts::new(PartConfig::shipped(), [Some(1.0); 3]);
    let target = Quat::from_yaw_pitch(0.3, 0.0);
    for _ in 0..60 {
        parts.apply(target, 1.0 / 30.0);
    }
    let (head_yaw, _) = parts.head.angles();
    assert!(head_yaw.abs() > 0.1, "the head turns: {head_yaw}");
    assert_eq!(parts.body.angles(), (0.0, 0.0), "the body is off by default");
    let weights = parts.head.pose().weights;
    assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-3, "{weights:?}");

    let mut aim = Aim::default();
    aim.mode = LookMode::Automatic;
    aim.disable();
    assert_eq!(aim.mode, LookMode::Returning);
    aim.finish_apply(Quat::IDENTITY);
    assert_eq!(aim.mode, LookMode::Off);

    let mut automatic = Aim::default();
    automatic.mode = LookMode::Automatic;
    automatic.reset_to_neutral(&mut parts);
    assert_eq!(automatic.mode, LookMode::Automatic, "restarted");
    automatic.reset_to_neutral_no_restart(&mut parts);
    assert_eq!(automatic.mode, LookMode::Off);

    let mut switches = Switches::default();
    switches.set_parts_for_combat(true);
    assert_eq!(switches.in_use(), [false, false, false]);
}

/// Property 9, the tie (`CCCreature::OnAttachPointEvent` 0x0069E5B0, `SyncAlign::SetRate` 0x007C1690,
/// `ReverseIfPositive` 0x007C1A30, `StepToGoal` 0x007C1880, `CCCreature::OnCommandStarted` 0x006A00B0): event 34 with a
/// rate over 99 ties the creature to its partner's hook at once; its command's start unties it and clears its root
/// motion's flags; a command's end reverses a running tie to -10, which steps it back to the root motion's place and
/// unties it within 0.1. Exact: tied, attached, untied.
#[test]
fn a_tie_holds_the_creature_on_its_partner_until_a_command_unties_or_reverses_it() {
    let (mut w, area) = world();
    let owner = creature(&mut w, area, 0, Vec3::ZERO);
    let partner = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    w.model_state_mut(partner).unwrap().posed.crust_nodes = vec![(HOOK_ID, Vec3::new(1.0, 0.0, 0.0))];
    w.model_state_mut(owner).unwrap().posed.root_node = Some((Vec3::ZERO, Quat::IDENTITY));
    w.sync_bind(owner, partner);

    sync_align::on_attach_point_event(&mut w, owner, VICTIM_ATTACH_EVENT, "100");
    let record = w.sync_align(owner).and_then(|s| s.record()).cloned().expect("a record");
    assert!(record.reached && w.sync_rate_runs(owner), "tied at once above 99");
    assert_eq!(record.creature, Some(partner));

    w.creature_mut(owner).unwrap().root_motion.run_without_clip();
    sync_align::on_command_started(&mut w, owner, 0);
    assert!(!w.sync_rate_runs(owner), "a command's start unties it");
    assert!(!w.creature_data(owner).root_motion.is_lunging(), "its flags cleared");

    sync_align::on_attach_point_event(&mut w, owner, VICTIM_ATTACH_EVENT, "5");
    w.creature_mut(owner).unwrap().root_motion = crate::ai::movement::root_motion::holding_a_clip();
    w.creature_mut(owner)
        .unwrap()
        .root_motion
        .rebase(Vec3::new(7.0, 7.0, 0.0));
    sync_align::reverse_if_positive(&mut w, owner);
    assert_eq!(
        w.sync_align(owner).and_then(|s| s.record()).map(|r| r.rate),
        Some(REVERSE_RATE)
    );
    assert_eq!(
        w.creature_data(owner).root_motion.origin(),
        w.place(owner).unwrap().position,
        "rebased on its place"
    );
    let model = (Vec3::new(0.05, 0.0, 0.0), Quat::IDENTITY);
    w.sync_reverse_step(owner, 0.1, model, Vec3::ZERO, 0.0, Vec3::Y);
    assert!(!w.sync_rate_runs(owner), "within 0.1 of its place: untied");
}

/// Property 10, the order in a frame (`CCCreature::AIUpdate` 0x006BD4D0, `CCObject::UpdateMovement` 0x00697C90): a clip
/// played in frame N holds the creature at once, and its root motion first moves it in the next update. Exact: the
/// order.
#[test]
fn a_clip_played_in_a_frame_first_moves_its_creature_in_the_next_update() {
    let from = Vec3::new(3.0, 0.0, 0.0);
    let mut motion = RootMotion::start(Straight, from, Vec3::Y, 1.0, 1.0, 1.0);
    assert!(motion.is_root_motion_clip_held(), "held from the play");
    let first = motion
        .update(40)
        .and_then(|p| p.place)
        .expect("the next update moves it");
    assert!((first - Vec3::new(3.0, 0.04, 0.0)).length() < NEAR, "{first:?}");
}

/// A clip with a gob track that walks 1 m a second along its own +y for 1 s and turns not at all.
#[derive(Clone)]
struct Straight;

impl GobClip for Straight {
    fn length(&self) -> f32 {
        1.0
    }
    fn translation_at(&self, seconds: f32) -> Option<Vec3> {
        Some(Vec3::new(0.0, seconds.min(1.0), 0.0))
    }
    fn rotation_at(&self, _: f32) -> Option<Quat> {
        None
    }
}

/// A drawn creature's movement animation with no transition clips (a walk in a tree with none): what the update asked.
#[derive(Default)]
struct Stage {
    stops: Vec<f32>,
}

impl StopClip<()> for Stage {
    fn stop_trigger_guard(&self, _: &MovementController<()>) -> f32 {
        0.0
    }
    fn stop_clip_travel_left(&self, _: &MovementController<()>) -> f32 {
        0.0
    }
}

impl MovementAnimation<()> for Stage {
    fn animated(&self) -> bool {
        true
    }
    fn measures_stop_clip(&self) -> bool {
        true
    }
    fn combat_tree(&self) -> bool {
        false
    }
    fn transition_carried(&self) -> bool {
        false
    }
    fn root_motion_clip_held(&self) -> bool {
        false
    }
    fn played_ms(&self, _: &()) -> i32 {
        0
    }
    fn enter_start(&mut self, _: &mut MovementController<()>, _: f32, _: f32) -> Option<Held<()>> {
        None
    }
    fn enter_stop(&mut self, _: &MovementController<()>, remaining: f32) -> Option<Held<()>> {
        self.stops.push(remaining);
        None
    }
    fn enter_turn_in_place(&mut self, _: &MovementController<()>, _: StandingTurn) -> Option<Held<()>> {
        None
    }
    fn clear_transition(&mut self, _: &Held<()>) {}
    fn resume_loops(&mut self, _: &mut crate::ai::movement::anim_controller::MovementAnimController<()>, _: bool) {}
    fn enter_idle(&mut self) {}
    fn play_loops(&mut self, _: &mut MovementController<()>, _: MoveInput, _: MoveFlags, _: i32) {}
}

/// A controller with a path from the origin to `end`, at a walk's speeds.
fn walker_to(end: Vec3) -> MovementController<()> {
    MovementController {
        path: vec![Vec3::ZERO, end],
        next: 1,
        walk_speed: 2.0,
        clip_speed: 2.0,
        run_speed: 5.0,
        run_clip_speed: 5.0,
        speed: 2.0,
        ..Default::default()
    }
}

/// One drawn update of 30 Hz at a walk from `at`.
fn update(w: &mut MovementController<()>, at: Vec3, clips: &mut Stage) {
    static NO_TARGET: fn(Vec3) -> Option<Vec3> = |_| None;
    let mut frame = Frame {
        ms: 33,
        position: at,
        orientation: Vec3::Y,
        ground_normal: Vec3::Z,
        pace: 2.0,
        in_combat: false,
        drawn: true,
        aim: &NO_TARGET,
    };
    w.update(&mut frame, Some(clips));
}

/// Property 6, what survives a play (`RootMotion::Start` 0x00A65BD0, `StartRootMotionLunge` 0x006A3C50,
/// `AnimBase::SetAnimationPaused` 0x00A5D820): the record is the creature's from its making; a play replaces the clip
/// (none for a clip with no gob track) and the time, and leaves the placement's target, its end time, the three flags
/// and the pause; a lunge sets its target and flags beside a clip held. Exact: which fields survive.
#[test]
fn a_new_play_keeps_the_targets_the_end_time_the_flags_and_the_pause() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let record = &mut w.creature_data_mut(c).root_motion;
    assert!(!record.runs(), "a new creature's record holds nothing");
    record.play(None, Vec3::ZERO, Vec3::Y, 1.0);
    record.start_lunge(Vec3::new(0.0, 1.0, 0.0), 500);
    record.set_paused(true);
    let mut held = RootMotion::start(Straight, Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
    held.start_lunge(Vec3::new(0.0, 1.0, 0.0), 500);
    assert!(
        held.is_root_motion_clip_held() && held.is_lunging(),
        "a lunge beside a clip held"
    );

    let record = &mut w.creature_data_mut(c).root_motion;
    record.play(None, Vec3::new(2.0, 0.0, 0.0), Vec3::Y, 1.0);
    assert!(record.is_lunging(), "the flags survive the play");
    assert_eq!(record.end_ms(), 500, "and the end time");
    assert!(
        record.update(100).is_none(),
        "and the pause: a paused record moves nothing"
    );
    record.set_paused(false);
    let place = record
        .update(100)
        .and_then(|p| p.place)
        .expect("eased toward the target");
    assert!(place.y > 0.0 && place.x < 2.0, "{place:?}");
}

/// Property 6, the flags' end (`Commands::EndShared` 0x00746900, `Commands::AttackEnd` 0x00746B30 ->
/// `CCCreature::ClearRootMotionFlags` 0x006A3CD0): every command's end clears the creature's ease and no-clip flags,
/// the clip held kept; an attack's end zeroes the end time with them. Exact: the flags and the end time.
#[test]
fn a_commands_end_clears_the_flags_and_an_attacks_end_its_end_time_too() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for (kind, end) in [
        (crate::game::commands::ATTACK, 0),
        (crate::game::commands::USE_ABILITY, 500),
    ] {
        let clip = crate::ai::movement::root_motion::Clip(std::sync::Arc::new(Straight));
        let mut lunging = RootMotion::start(clip, Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        lunging.start_lunge(Vec3::new(0.0, 1.0, 0.0), 500);
        w.creature_data_mut(c).root_motion = lunging;
        let ended = crate::game::commands::CommandData {
            kind,
            ..Default::default()
        };
        w.command_ended(
            &crate::game::NoTables,
            c,
            &ended,
            crate::game::commands::SUCCESSFUL,
            false,
        );
        let record = &w.creature_data(c).root_motion;
        assert!(!record.is_lunging(), "kind {kind}: the lunge is over");
        assert!(record.is_root_motion_clip_held(), "kind {kind}: the clip kept");
        assert_eq!(record.end_ms(), end, "kind {kind}");
    }
}

/// A look-at as a creature's figure makes it: the shipped part settings with their clips, the shipped globals.
fn a_look_at() -> crate::animation::looking::LookAt {
    crate::animation::looking::LookAt::new(PartConfig::shipped(), [Some(1.0); 3], Globals::shipped())
}

/// What the creature `c` playing row 1 hears, with the cut, the line and the stance left out.
fn hearing(c: u32) -> crate::animation::looking::Heard {
    crate::animation::looking::Heard {
        object: Some(c),
        playing: Some(1),
        ..Default::default()
    }
}

/// Property 10, the look-at's place in the frame (`CCCreature::UpdateLookAt` 0x0069EAF0 inside `CCCreature::AIUpdate`
/// 0x006BD4D0, before `AIMaster::UpdateObjects` 0x0064B010 steps the commands): a command's end in frame N resumes the
/// look-at at its update in frame N+1 (`EndShared` 0x00746900 -> `ResumeLookAt` 0x006A0040), what was written meanwhile
/// heard in the order of the calls, and the writes are gone once heard. Exact: the state.
#[test]
fn a_commands_end_reaches_the_look_at_at_its_next_update() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let mut look = a_look_at();
    look.neutral();
    assert_eq!(look.mode(), LookMode::Off);
    w.look_at(c).unwrap().resume();
    assert_eq!(look.mode(), LookMode::Off, "nothing before its update");
    look.hear(&w, &hearing(c));
    assert_eq!(look.mode(), LookMode::Automatic, "resumed at its update");
    crate::animation::looking::writes_heard(&mut w);
    assert!(w.look_at_written(c).is_none());

    // A pause then a resume in one frame end as the later (`SetAnimationPaused` 0x0069F590).
    crate::world::creature::setters::set_animation_paused(&mut w, c, true);
    crate::world::creature::setters::set_animation_paused(&mut w, c, false);
    look.hear(&w, &hearing(c));
    assert_eq!(look.mode(), LookMode::Automatic);
}

/// Property 8, a resume (`CCCreature::ResumeLookAt` 0x006A0040): an off look-at is enabled, a returning one is left to
/// return, and a row with DisableLookAt puts it to neutral and off. Exact: the state.
#[test]
fn a_resume_enables_an_off_look_at_and_leaves_a_returning_one() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let mut returning = a_look_at();
    w.look_at(c).unwrap().disable();
    returning.hear(&w, &hearing(c));
    crate::animation::looking::writes_heard(&mut w);
    assert_eq!(returning.mode(), LookMode::Returning);
    w.look_at(c).unwrap().resume();
    returning.hear(&w, &hearing(c));
    assert_eq!(returning.mode(), LookMode::Returning, "state 2 is left as it is");

    let mut disabled = a_look_at();
    let heard = crate::animation::looking::Heard {
        disables_look_at: true,
        ..hearing(c)
    };
    disabled.hear(&w, &heard);
    assert_eq!(disabled.mode(), LookMode::Off, "DisableLookAt: neutral and off");
    crate::animation::looking::writes_heard(&mut w);

    let none = crate::animation::looking::Heard {
        playing: None,
        ..hearing(c)
    };
    let mut off = a_look_at();
    off.neutral();
    w.look_at(c).unwrap().resume();
    off.hear(&w, &none);
    assert_eq!(off.mode(), LookMode::Off, "no animation object: nothing");
}

/// Property 7, the slots a conversation writes (`~Conversation` 0x007F0F50, `CAmbientDialogManager::PlayLine`
/// 0x006FE4A0, `EndEntry` 0x006FF020, `ShowLine` 0x0068E250): a line with no cut makes its speaker and listener each
/// the other's slot 1; the conversation's end clears the slot of each participant only; a bark's line sets it again; a
/// creature is never its own target (`SetTargetSlot` 0x006CA950). Exact: the slot.
#[test]
fn a_conversation_writes_slot_1_of_its_speaker_and_listener_alone() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::ZERO);
    let speaker = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let bystander = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
    let line = crate::animation::looking::Heard {
        line: Some((speaker, me)),
        talking: true,
        ..hearing(me)
    };
    let mut look = a_look_at();
    look.hear(&w, &line);
    assert_eq!(look.slots()[0], Some(speaker));
    let mut other = a_look_at();
    other.take_writes(&w, bystander);
    w.look_at(bystander).unwrap().set_conversation_target(Some(speaker));
    other.take_writes(&w, bystander);
    crate::animation::looking::writes_heard(&mut w);

    w.look_at(me).unwrap().release_eye_offset();
    w.look_at(me).unwrap().set_conversation_target(None);
    look.take_writes(&w, me);
    other.take_writes(&w, bystander);
    assert_eq!(look.slots()[0], None, "cleared at the end");
    assert_eq!(other.slots()[0], Some(speaker), "another creature's is not taken");
    crate::animation::looking::writes_heard(&mut w);

    w.look_at(me).unwrap().set_conversation_target(Some(me));
    look.take_writes(&w, me);
    assert_eq!(look.slots()[0], None, "never its own target");
}
