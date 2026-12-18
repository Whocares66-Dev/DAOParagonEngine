//! The anim controller's side of a move, frame by frame in the order the walk system takes it: `UpdateSpeed`
//! (0x00A635D0) writes the target speed, `PushAnimInput` (0x00A63520) gives it to `SetInput` (0x00A6B180), and
//! `UpdateMotion` (0x00A6BD80) in mode 4 begins the start again for a run.

use super::MovementController;
use crate::ai::movement::MoveFlags;
use crate::ai::movement::anim_controller::Mode;
use crate::ai::movement::transition::Held;
use crate::ai::movement::transition::restarts_start;
use crate::ai::movement::{LeafPhase, Motion};
use crate::math::{Vec2, Vec3};

/// Fixture: a walking speed (an appearance's Game_WalkSpeed), metres a second.
const WALK: f32 = 1.5;
/// Fixture: a running speed (Game_RunSpeed).
const RUN: f32 = 4.5;
/// Fixture: a 60 Hz frame as the controller takes it, whole milliseconds.
const FRAME_MS: i32 = 16;
/// Fixture: how far the start clip has played, milliseconds, inside the restart's quarter second.
const EARLY_MS: i32 = 100;
/// Fixture: a stop clip's row its clips' event 25 named.
const STOP_ROW: i32 = 74;

fn walker() -> MovementController {
    MovementController {
        walk_speed: WALK,
        run_speed: RUN,
        path: vec![Vec3::ZERO, Vec3::Y * 10.0],
        next: 1,
        ..Default::default()
    }
}

/// Fixture: the creature is drawn (the byte +0x74), so its anim controller runs.
const DRAWN: bool = true;
/// Fixture: the row of the start clip held.
const START_ROW: i32 = 84;

/// The start clip a drawn creature plays as it sets off (the anim controller's mode 4).
fn start() -> Held {
    Held {
        kind: crate::ai::movement::transition::Kind::Start,
        row: START_ROW,
        node: (),
    }
}

/// One frame of a mover: the speed toward `pace` (a start held from an earlier frame: at once) and the target speed
/// pushed to the anim controller; answers whether `UpdateMotion` in mode 4 begins the start again.
fn frame(w: &mut MovementController, pace: f32, start_held: bool) -> bool {
    w.anim
        .set_mode(start_held.then(start).map_or(Mode::Motion, Mode::Transition));
    w.step_speed(true, pace, FRAME_MS, DRAWN);
    let previous = w.push_anim_target();
    start_held && restarts_start(EARLY_MS, previous, w.anim.target_speed, w.run_speed)
}

/// A run sets off from standing: in its first frame `FollowPath` (0x00A64350) steps the speed before the anim
/// controller's update has entered the start (`UpdateAnimController` 0x00A63CE0 comes after it in `Update`
/// 0x00A644E0), so the speed climbs from 0 at 8 m/s²; from the next frame, the start held (mode 4), `UpdateSpeed`
/// (0x00A635D0, 0x00A63603) gives it the pace whole. A creature not drawn has no anim controller and always climbs.
#[test]
fn a_run_set_off_climbs_in_its_first_frame_and_takes_its_pace_once_its_start_plays() {
    let mut w = walker();
    w.set_off();
    frame(&mut w, RUN, false);
    assert_eq!(
        w.speed,
        crate::ai::movement::update_speed(0.0, RUN, FRAME_MS, false, 0.0)
    );
    assert!(w.speed < RUN, "the set-off frame climbs: {}", w.speed);
    frame(&mut w, RUN, true);
    assert_eq!(w.speed, RUN, "the start held: the pace at once");

    let mut hidden = walker();
    hidden.set_off();
    hidden.anim.set_mode(Mode::Transition(start()));
    hidden.step_speed(true, RUN, FRAME_MS, !DRAWN);
    assert!(hidden.speed < RUN, "not drawn: no anim mode is read");
}

/// `EnterStart` (0x00A6AE30) chooses the start by the move direction this frame's `FollowPath` (0x00A64350) has
/// just stored (+0x80), which the anim input carries (+0xF0): a run facing +y whose path turns 20 cm to its right
/// and then runs back behind it aims, on the follower's first call, past the near waypoint at the one after it, so
/// it sets off with the start that turns it about (row 87, the 180-degree run to the right), not the 90-degree one
/// the way to the near waypoint would give (row 91).
#[test]
fn a_start_is_chosen_by_the_way_the_frames_step_went() {
    /// Fixture: the near waypoint, 20 cm to the creature's right: within the half metre the follower looks past.
    const NEAR: Vec3 = Vec3::new(0.2, 0.0, 0.0);
    /// Fixture: the waypoint after it, five metres behind.
    const BEHIND: Vec3 = Vec3::new(0.2, -5.0, 0.0);
    /// The 180-degree run start to the right, and the 90-degree one (`EnterStart`'s rows 0x57 and 0x5B).
    const ABOUT_RIGHT: i32 = 87;
    const QUARTER_RIGHT: i32 = 91;
    let mut w = MovementController::<()> {
        run_speed: RUN,
        path: vec![Vec3::ZERO, NEAR, BEHIND],
        next: 1,
        ..Default::default()
    };
    w.set_off();
    w.step_speed(true, RUN, FRAME_MS, DRAWN);
    let points: Vec<Vec2> = w.path.iter().map(|p| p.xy()).collect();
    let followed = crate::ai::movement::follow_path(crate::ai::movement::FollowPathInput {
        remaining: w.distance_to_end(Vec3::ZERO),
        guard: Some(0.0),
        travel_left: 0.0,
        here: Vec2::ZERO,
        path: &points,
        next: w.next,
        stop_radius: 0.0,
        step: crate::ai::movement::step_length(w.speed, FRAME_MS),
        slope: 1.0,
        previous: w.move_dir,
        fresh: true,
        target_direction: &|_| None,
    })
    .step
    .expect("a distance left: the follower steps");
    w.move_dir = followed.move_dir;
    // The follower's desired facing along its way, which the move flags' forward bit reads.
    w.desired_facing = followed.desired_facing.extend(0.0);
    assert_eq!(w.start_clip(true).map(|s| s.0), Some(ABOUT_RIGHT));
    w.move_dir = NEAR.xy().normalized();
    assert_eq!(
        w.start_clip(true).map(|s| s.0),
        Some(QUARTER_RIGHT),
        "the way to the near waypoint alone"
    );
}

/// A walk set off and turned to a run while its start clip has played less than a quarter second: the next frame's
/// target speed is a run's where the last was a walk's, and the start is begun again (0x00A6BDEF), once.
#[test]
fn update_motion_0x00a6bd80_begins_a_walks_start_again_for_a_run() {
    let mut w = walker();
    w.set_off();
    // The set-off frame (mode 1 to 4): `UpdateMotion` takes the mode-1 branch, no restart test.
    assert!(!frame(&mut w, WALK, false));
    assert_eq!(w.anim.target_speed, WALK);
    // The run asked: +0xD8 the walk's, +0x138 the run's.
    assert!(frame(&mut w, RUN, true));
    // The frame after: both the run's.
    assert!(!frame(&mut w, RUN, true));
}

/// A run set off as a run is never begun again: its first input's target is a run's, and the set-off frame takes
/// the mode-1 branch, so no frame in mode 4 sees a walk's before a run's.
#[test]
fn update_motion_0x00a6bd80_leaves_a_runs_start() {
    let mut w = walker();
    w.set_off();
    assert!(!frame(&mut w, RUN, false));
    assert!(!frame(&mut w, RUN, true));
    // A run turned to a walk is not a restart either (0x00A6BDDC: last frame's is a run's).
    assert!(!frame(&mut w, WALK, true));
}

/// `OnEnterStartMode` (0x00A6B710, 0x00A6B714..0x00A6B719): the loops' phase an event 26 left is zeroed, so the
/// loops' next restart is at 0; and (0x00A6B71F) the stop row named (+0x60) is forgotten, so the chooser has none.
/// The start's lock (+0x6E) and the standing ask are not its.
#[test]
fn on_enter_start_mode_0x00a6b710_clears_the_phase_and_the_stop_row() {
    let mut w = walker();
    w.anim.leaf_phase.set_from_text("21");
    w.anim.stop_row = STOP_ROW;
    w.anim.start_locked = true;
    w.turning = Some(Vec3::X);
    w.anim.enter_start_mode();
    assert_eq!(w.anim.leaf_phase, LeafPhase::default());
    assert_eq!(w.anim.leaf_phase.restart(false, 0.0, 0.0), Some(0.0));
    assert_eq!(w.anim.stop_row, 0);
    assert_eq!(crate::ai::movement::transition::stop_row(w.anim.stop_row), None);
    assert!(w.anim.start_locked);
    assert_eq!(w.turning, Some(Vec3::X));
}

/// Setting off from idle (`UpdateMotion` 0x00A6BDA2: mode 1 to 4) enters the start: the phase and the stop row go
/// with the state's change to moving.
#[test]
fn on_enter_start_mode_0x00a6b710_setting_off_from_idle_enters_it() {
    let mut w = walker();
    w.anim.stop_row = STOP_ROW;
    w.anim.leaf_phase.set_from_text("34");
    w.set_off();
    assert_eq!(w.motion, Motion::Moving);
    assert_eq!(w.anim.stop_row, 0);
    assert_eq!(w.anim.leaf_phase, LeafPhase::default());
}

/// A start begun again from a start (mode 4 to 4, `UpdateMotion` 0x00A6BDF5) enters it too: a phase or a stop row
/// named under the first start is cleared, the state left moving.
#[test]
fn on_enter_start_mode_0x00a6b710_a_start_begun_again_clears_them_too() {
    let mut w = walker();
    w.set_off();
    w.anim.stop_row = STOP_ROW;
    w.anim.leaf_phase.set_from_text("4");
    w.anim.enter_start_mode();
    assert_eq!(w.motion, Motion::Moving);
    assert_eq!(w.anim.stop_row, 0);
    assert_eq!(w.anim.leaf_phase, LeafPhase::default());
}

/// `UpdateMotion`'s head (0x00A6BD88..0x00A6BD98): a move that turns from forward to backward forgets the stop clip
/// named; one that keeps its way keeps it; flags with no motion bit (`UpdateNoMotion`) forget nothing but are kept,
/// so the next frame compares with them (0x00A6BF59).
#[test]
fn update_motion_0x00a6bd80_forgets_the_stop_when_the_backward_bit_changes() {
    let forward = MoveFlags {
        forward: true,
        ..MoveFlags::NONE
    };
    let backward = MoveFlags {
        backward: true,
        ..MoveFlags::NONE
    };
    let mut w = walker();
    w.anim.stop_row = STOP_ROW;
    w.anim.update_flags(forward);
    assert_eq!(w.anim.stop_row, STOP_ROW, "no backward bit before nor now");
    w.anim.update_flags(forward);
    assert_eq!(w.anim.stop_row, STOP_ROW, "the same way");
    w.anim.update_flags(backward);
    assert_eq!(w.anim.stop_row, 0, "forward to backward");

    w.anim.stop_row = STOP_ROW;
    w.anim.update_flags(MoveFlags::NONE);
    assert_eq!(
        w.anim.stop_row, STOP_ROW,
        "no motion bit: `UpdateNoMotion`, nothing forgotten"
    );
    assert_eq!(w.anim.kept_flags, MoveFlags::NONE);
    w.anim.update_flags(forward);
    assert_eq!(
        w.anim.stop_row, STOP_ROW,
        "compared with the kept none, not the backward before it"
    );
}

/// `UpdateMotion` in the stop's mode (8) or the turn's (0x10), 0x00A6BDA7..0x00A6BE04: a new move cuts the stop or
/// the turn at once and sets off as from idle (`SetMode(4, 0)`), its start entered: the stop row named forgotten.
#[test]
fn update_motion_0x00a6bd80_a_move_cuts_a_stop_or_a_turn_and_sets_off() {
    for from in [Motion::Stopping, Motion::Turning] {
        let mut w = walker();
        w.set_state(from);
        w.anim.stop_row = STOP_ROW;
        w.set_state(Motion::Idle);
        w.set_off();
        assert_eq!(w.motion, Motion::Moving, "from {from:?}");
        assert_eq!(w.anim.stop_row, 0, "from {from:?}");
    }
}

/// `UpdateMotion` in the motion mode (2): neither a set-off nor a restart (0x00A6BDB4 `JNZ` to the return); with
/// the way kept, the stop row named stays and the controller keeps moving.
#[test]
fn update_motion_0x00a6bd80_leaves_the_motion_mode_as_it_is() {
    let forward = MoveFlags {
        forward: true,
        ..MoveFlags::NONE
    };
    let mut w = walker();
    w.set_off();
    w.anim.stop_row = STOP_ROW;
    w.anim.update_flags(forward);
    w.anim.update_flags(forward);
    assert_eq!(w.motion, Motion::Moving);
    assert_eq!(w.anim.stop_row, STOP_ROW);
}
