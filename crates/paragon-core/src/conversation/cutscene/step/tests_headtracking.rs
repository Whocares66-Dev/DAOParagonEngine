use super::super::{ActorState, Ctx, PlayerState, update_action};
use super::{Curves, action, actor};
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actor_realign::Realign;
use crate::conversation::cutscene::tests_support::cut;

/// A head tracking from `start` to 9, its RealignStart `realign_start`, of an actor with a look-at or not, updated
/// at the cut's time `t` in a cut of `fps` frames a second.
fn headtracking_at(realign_start: bool, look_at: bool, fps: f32, start: f32, t: f32, state: &mut ActorState) {
    let mut tracking = action(ActionKind::Headtracking, 10, start, 9.0);
    tracking.realign_start = realign_start;
    let actors = [actor(7, vec![tracking])];
    let has_look_at = [look_at];
    let ctx = Ctx {
        fps,
        has_look_at: &has_look_at,
        ..cut(&actors, &Curves)
    };
    update_action(&ctx, 0, 0, t, state, &mut PlayerState::default());
}

/// `ActionHeadtracking::Update` 0x007D0D00: an actor with no look-at (`GetLookAt` null, the JZ at 0x007D0D1A) is
/// left as it was: no realign, no step, no applied time.
#[test]
fn action_headtracking_0x007d0d00_does_nothing_without_a_look_at() {
    let mut state = ActorState::default();
    headtracking_at(true, false, 4.0, 2.0, 3.0, &mut state);
    assert_eq!(state.realign, Realign::default());
    assert!(!state.realign_due);
    assert!(state.head_steps.is_empty());
    assert!(state.head_applied.is_empty());
}

/// 0x007D0D7B-0x007D0DB4: the first update with RealignStart sets +0x15E, +0x15F and +0x161 and realigns at once.
#[test]
fn action_headtracking_0x007d0d00_first_update_with_realign_start_realigns() {
    let mut state = ActorState::default();
    headtracking_at(true, true, 4.0, 2.0, 2.0, &mut state);
    assert!(state.realign.offset && state.realign.skip_test && state.realign.start);
    assert!(state.realign_due);
}

/// 0x007D0D7F: a first update with RealignStart clear sets no realign flag and asks no realign.
#[test]
fn action_headtracking_0x007d0d00_first_update_without_realign_start_sets_nothing() {
    let mut state = ActorState::default();
    headtracking_at(false, true, 4.0, 2.0, 2.0, &mut state);
    assert_eq!(state.realign, Realign::default());
    assert!(!state.realign_due);
}

/// The JZ on the first-update byte (+0x14) at 0x007D0D44: an update after the first sets nothing, RealignStart or
/// not.
#[test]
fn action_headtracking_0x007d0d00_later_update_does_not_realign() {
    let mut state = ActorState::default();
    state.updated.insert(0);
    headtracking_at(true, true, 4.0, 2.0, 2.6, &mut state);
    assert!(!state.realign.offset && !state.realign.skip_test && !state.realign.start);
    assert!(!state.realign_due);
}

/// 0x007D0E35-0x007D0E3C: a step is one frame of the cut, 1 / fps: at 4 frames a second, 0.6 s in takes two of
/// 0.25.
#[test]
fn action_headtracking_0x007d0d00_step_is_one_cut_frame() {
    let mut state = ActorState::default();
    headtracking_at(false, true, 4.0, 2.0, 2.6, &mut state);
    assert_eq!(state.head_steps, vec![0.25, 0.25]);
    let mut fine = ActorState::default();
    headtracking_at(false, true, 8.0, 2.0, 2.6, &mut fine);
    assert_eq!(fine.head_steps, vec![0.125; 4]);
}

/// 0x007D0EB6-0x007D0EBF: steps are taken while the applied time plus a step is at most the action's time, the end
/// included; each is added to the applied time (+0x34) and handed to `Apply` (0x007D0E9A).
#[test]
fn action_headtracking_0x007d0d00_takes_steps_up_to_the_time_inclusive() {
    let mut state = ActorState::default();
    headtracking_at(false, true, 4.0, 2.0, 2.5, &mut state);
    assert_eq!(state.head_steps, vec![0.25, 0.25]);
    assert_eq!(state.head_applied[&0], 0.5);
    let mut short = ActorState::default();
    headtracking_at(false, true, 4.0, 2.0, 2.49, &mut short);
    assert_eq!(short.head_steps, vec![0.25]);
    assert_eq!(short.head_applied[&0], 0.25);
}

/// 0x007D0EA2: each step sets the applied flag +0x162; an update with no step due leaves it as it was, set or
/// clear.
#[test]
fn action_headtracking_0x007d0d00_applied_flag_only_by_a_step() {
    let mut state = ActorState::default();
    headtracking_at(false, true, 4.0, 2.0, 2.1, &mut state);
    assert!(!state.realign.applied);
    headtracking_at(false, true, 4.0, 2.0, 2.3, &mut state);
    assert!(state.realign.applied);
    headtracking_at(false, true, 4.0, 2.0, 2.4, &mut state);
    assert!(state.realign.applied, "no step: left set");
}

/// The applied time (+0x34) carries between updates: steps count from the action's start, none taken twice.
#[test]
fn action_headtracking_0x007d0d00_takes_no_step_twice() {
    let mut state = ActorState::default();
    headtracking_at(false, true, 4.0, 2.0, 2.3, &mut state);
    headtracking_at(false, true, 4.0, 2.0, 2.3, &mut state);
    headtracking_at(false, true, 4.0, 2.0, 2.75, &mut state);
    assert_eq!(state.head_steps, vec![0.25, 0.25, 0.25]);
    assert_eq!(state.head_applied[&0], 0.75);
}

/// `LookAt::Apply` (0x007D0E9A) runs once per step, in order, and not at all with none due: the steps listed for
/// the host are exactly those, an update with none due adding nothing, and a jump ahead adding every step it
/// passed.
#[test]
fn action_headtracking_0x007d0d00_hands_each_step_to_apply_in_order() {
    let mut state = ActorState::default();
    headtracking_at(false, true, 4.0, 2.0, 2.2, &mut state);
    assert!(state.head_steps.is_empty(), "no step, no apply");
    headtracking_at(false, true, 4.0, 2.0, 3.0, &mut state);
    assert_eq!(state.head_steps, vec![0.25; 4]);
    state.head_steps.clear();
    headtracking_at(false, true, 4.0, 2.0, 3.1, &mut state);
    assert!(state.head_steps.is_empty());
}

/// The constructor leaves the applied time (+0x34) at 0 (FLDZ at 0x007DA922, FSTP at 0x007DA926), so the first
/// update counts the look's steps from the action's start: 0.35 s into the action with steps of 0.1 it takes three,
/// and none of the cut's time before the start is counted.
#[test]
fn action_headtracking_0x007da820_applied_time_starts_at_zero() {
    let mut state = ActorState::default();
    headtracking_at(false, true, 10.0, 2.0, 2.35, &mut state);
    assert!((state.head_applied[&0] - 0.3).abs() < 1e-5, "{:?}", state.head_applied);
    assert!(state.realign.applied);
}

/// With the applied time 0 from the constructor (0x007DA926), an update at the action's very start has no whole
/// step to take: the applied time stays 0 and the applied flag is not set.
#[test]
fn action_headtracking_0x007da820_no_step_is_due_at_the_start() {
    let mut state = ActorState::default();
    headtracking_at(false, true, 10.0, 2.0, 2.0, &mut state);
    assert_eq!(state.head_applied[&0], 0.0);
    assert!(!state.realign.applied);
}

/// RealignStart (+0x30) as the constructor stored it (SETNZ at 0x007DA8FB, the store at 0x007DA901) is what the
/// first update reads: set, the first update realigns the look-at at once; clear, it does not.
#[test]
fn action_headtracking_0x007da820_realign_start_as_stored_decides_the_first_update() {
    let mut set = ActorState::default();
    headtracking_at(true, true, 10.0, 2.0, 2.0, &mut set);
    assert!(set.realign_due);
    let mut clear = ActorState::default();
    headtracking_at(false, true, 10.0, 2.0, 2.0, &mut clear);
    assert!(!clear.realign_due);
}

/// The applied time is zeroed by the constructor alone (0x007DA926), not by each update: a second update 0.55 s in
/// goes on from the first's 0.3 to 0.5, and one with no further step due leaves it and takes none.
#[test]
fn action_headtracking_0x007da820_applied_time_carries_between_updates() {
    let mut state = ActorState::default();
    headtracking_at(false, true, 10.0, 2.0, 2.35, &mut state);
    headtracking_at(false, true, 10.0, 2.0, 2.55, &mut state);
    assert!((state.head_applied[&0] - 0.5).abs() < 1e-5, "{:?}", state.head_applied);
    state.realign.step();
    headtracking_at(false, true, 10.0, 2.0, 2.56, &mut state);
    assert!((state.head_applied[&0] - 0.5).abs() < 1e-5, "{:?}", state.head_applied);
    assert!(!state.realign.applied);
}
