use crate::ai::movement::Motion;

/// The weight the next animation must be over for `PlayTransition` (0x00A6A300) to take it as wholly in (the double at
/// 0x00B596E0, the float 0.999999 widened, compared at 0x00A6A3AE: a weight at it, under it or NaN is not).
const FULL_WEIGHT: f32 = 0.999_999;

/// The blend `PlayTransition` (0x00A6A300) hands `AnimBase::SetCurrentAnimation` (0x00A5FCC0) with the movement tree's
/// row 0 (the float at 0x00B03B08, pushed at 0x00A6A406, 0x00A6A63D and 0x00A6A733): a rate in weight a second, which
/// `AnimBase::PlayCurrentAnimation` (0x00A5F9C0) fades the animation left at (its `SetWeightById` at 0x00A5FBA9).
pub const LEFT_ANIMATION_RATE: f32 = 2.5;

/// The blend the animation a transition clip takes the tree from fades out over ([`play_transition`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftFade {
    /// The movement tree's blend (`MovementAnimController` +0x50), the one the transition clip comes in over.
    Tree,
    /// [`LEFT_ANIMATION_RATE`], the blend of the `SetCurrentAnimation` that left it.
    Animation,
}

/// What `PlayTransition` does to the animation base once its clip plays ([`play_transition`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handover {
    /// How many times the movement tree's row 0 is made the current animation (`AnimBase::SetCurrentAnimation`
    /// 0x00A5FCC0).
    pub records: u32,
    /// The blend the animation that was current fades out over.
    pub left: LeftFade,
}

/// Part of `MovementAnimController::PlayTransition` (0x00A6A300): once its clip plays (0x00A6A39A on), how the tree is
/// handed from the animation that was current (`current`, AnimBase +0x13C) to the transition clip, by the weight
/// (`next_weight`, `AnimBase::GetWeightById` 0x00A5F810 at 0x00A6A3A9) of the next animation (`next`, +0x140, read at
/// 0x00A6A3A0).
///
/// - With the next animation wholly in (over [`FULL_WEIGHT`]) row 0 is made current twice: at 0x00A6A417, whose
///   `PlayCurrentAnimation` (0x00A5F9C0) sets the animation left to 0 at [`LEFT_ANIMATION_RATE`] (0x00A5FBA9), and in
///   the tail at 0x00A6A744, which finds row 0 left and fades nothing (`SetWeightById` 0x00A5C840 does nothing for row
///   0, 0x00A5C84F). Between them the tail sets the next animation to 0 over the tree's blend (0x00A6A6CE), so an
///   animation left that is its own next one (a loop: the pause) goes out over the tree's blend.
/// - Else row 0 is made current once, in the tail, after the next animation is set to 0 over the tree's blend: the
///   animation left, the next one or not, goes out at [`LEFT_ANIMATION_RATE`].
/// - With row 0 already current no animation is left (0x00A5C84F): the movement tree's own clips go out with its
///   `Motion` weight, over the tree's blend (0x00A6A795).
///
/// Every path ends in the tail (0x00A6A6B9): the three `FindBlendCurve` (0x00A5F350) branches find no curve in the
/// shipped game, whose `.tbi` pairs are keyed by clip file names no tree holds (DAOLib dev/ANIMATION.md, "The .tbi
/// files").
pub fn play_transition(current: i32, next: i32, next_weight: f32) -> Handover {
    let full = next_weight > FULL_WEIGHT;
    let left = if current == 0 || (full && next == current) {
        LeftFade::Tree
    } else {
        LeftFade::Animation
    };
    Handover {
        records: if full { 2 } else { 1 },
        left,
    }
}

/// The current animation id the movement controller records for its own clips (its cycles, starts and stops): 0, the
/// movement tree, which `MovementAnimController::OnEnterMotionMode` (at 0x00A6A90E) and `PlayTransition` (0x00A6A417,
/// 0x00A6A64E, 0x00A6A744) pass to `AnimBase::SetCurrentAnimation`, and which `EnterIdle` tests for (0x00A6AC25).
pub const MOVEMENT_ANIMATION: i32 = 0;

/// What `EnterIdle` does to the animation base over the movement tree ([`enter_idle`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdlePause {
    /// The row made the current animation and played over the tree's blend (+0x50): the `PUSH 0x1` at 0x00A6AC7F, the
    /// pause.
    pub row: i32,
    /// The row stored as the next animation (AnimBase +0x140) once the play is done (0x00A6ACA8).
    pub next: i32,
}

/// `MovementAnimController::EnterIdle` (0x00A6ABF0) on the animation base: where the current animation (`current`,
/// AnimBase +0x13C) is the movement tree's row 0 (0x00A6AC25), the pause (row 1) is played by
/// `AnimBase::SetCurrentAnimation` (0x00A5FCC0 at 0x00A6AC81) at speed 1 from its start over the tree's blend (+0x50),
/// and then stored as the next animation too (+0x140, 0x00A6ACA8), whatever the play itself made the next one. Any
/// other current animation (a scripted one, a cast: the `JNZ` at 0x00A6AC2C) is left with its previous and next: none.
///
/// The rest of the function is the controller's and the tree's: the lean reset (`LeanController::Reset` 0x00A6E200 at
/// 0x00A6AC1D, `MovementController::hard_stop` and the app's idle frames), the tree's weight to 0 over the blend (slot
/// 0x88 at 0x00A6ACD5) and `DeactivateWhenFaded` (0x00A69DF0, `MovementController::set_move_weights`).
pub fn enter_idle(current: i32) -> Option<IdlePause> {
    (current == MOVEMENT_ANIMATION).then_some(IdlePause {
        row: crate::game::performing::PAUSE_ROW,
        next: crate::game::performing::PAUSE_ROW,
    })
}

/// The run loops' Animations rows (the five dwords at 0x00B59A84, which the vector at 0x00C4C89C holds): a clip of one
/// of these raising event 25 names the stop only while the run weighs at least the walk ([`takes_set_transition`]).
pub const RUN_LOOP_ROWS: [i32; 5] = [70, 71, 72, 66, 65];

/// The walk loops' Animations rows (the eight dwords at 0x00B59A98, which the vector at 0x00C4C8AC holds): a clip of
/// one of these raising event 25 names the stop only while the walk weighs at least the run and the forward walk at
/// least the backward ([`takes_set_transition`]).
pub const WALK_LOOP_ROWS: [i32; 8] = [56, 79, 78, 57, 52, 55, 54, 53];

/// The movement tree's weights `OnAnimEvent` (0x00A6BFA0) reads by name (`AnimBase::GetWeight` 0x00A5EFA0): `paramRun`
/// (0x00C4C5D8), `paramWalk` (0x00C4C5F4), `paramWalkForward` (0x00C4C62C) and `paramWalkBackward` (0x00C4C610). A tree
/// with no weights answers 0 for each.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoopWeights {
    pub run: f32,
    pub walk: f32,
    pub forward: f32,
    pub backward: f32,
}

/// Part of `MovementAnimController::OnAnimEvent` (0x00A6BFA0), case 0x19 (`MvmtSetTransition`): whether the row the event's text
/// names (+0x1C) is stored as the stop to play next (+0x60), by the row of the clip raising it (`GetAnimId` 0x005CB780
/// of the event's clip name, +0x18; `raising`):
/// - one of [`RUN_LOOP_ROWS`] (`VectorContains` 0x008663A0 at 0x00A6C0FF): only in the anim controller's mode 2 (+0x54,
///   the loops played: `moving_mode`) and with `paramWalk` not above `paramRun` (`FCOMP` / `TEST AH, 0x41` at
///   0x00A6C134..0x00A6C13D: an unordered compare stores too);
/// - else one of [`WALK_LOOP_ROWS`] (0x00A6C152): only in mode 2, with `paramRun` not above `paramWalk`
///   (0x00A6C187..0x00A6C190) and `paramWalkBackward` not above `paramWalkForward` (0x00A6C1B8..0x00A6C1C1);
/// - any other clip's (a start's, a stop's) at once (0x00A6C1CB).
///
/// The branch for row 0x37 (0x00A6C1C8..0x00A6C233: the walk dominant and the backward walk at least the forward) is
/// not ported: 55 is in [`WALK_LOOP_ROWS`], whose test comes first, so no clip reaches it.
pub fn takes_set_transition(raising: i32, moving_mode: bool, w: LoopWeights) -> bool {
    // `FCOMP` sets C0 or C3 (the `TEST AH, 0x41`) for below, equal and unordered: all but above.
    let not_above = |a: f32, b: f32| a.partial_cmp(&b) != Some(std::cmp::Ordering::Greater);
    if RUN_LOOP_ROWS.contains(&raising) {
        moving_mode && not_above(w.walk, w.run)
    } else if WALK_LOOP_ROWS.contains(&raising) {
        moving_mode && not_above(w.run, w.walk) && not_above(w.backward, w.forward)
    } else {
        true
    }
}

/// Which transition a held clip is (the anim controller's mode while it plays: 4 a start, 8 a stop, 0x10 a turn).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Start,
    Stop,
    Turn,
}

/// The anim controller's mode (+0x54) a transition ends into ([`end_transition`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndsIn {
    /// Mode 2: the walk and run loops (`OnEnterMotionMode` 0x00A6A830).
    Motion,
    /// Mode 1: the pause (`OnEnterIdleMode` 0x00A6B6C0).
    Idle,
}

/// `MovementAnimController::EndTransition` (0x00A6BF70): the mode `SetMode` (0x00A6BC40) is given as a transition ends,
/// by the mode it ends in (+0x54, `kind`): a start (4) goes on to the loops (mode 2, 0x00A6BF8C), a stop (8) or a turn
/// (0x10) to the pause (mode 1, 0x00A6BF82). It ends a transition whose clip has run out (`OnAnimEvent` 0x00A6BFA0,
/// 0x00A6C035) and one with no clip to play (`PlayTransition` 0x00A6A300 at 0x00A6A390, and `EnterStart`, `EnterStop`
/// and `EnterTurnInPlace` with no node for the row).
///
/// In any other mode the function does nothing (the `JNZ` at 0x00A6BF80): that is no transition, which no [`Kind`] is,
/// and the app calls this only for a transition. `SetMode`'s second argument is 0 on both paths; only mode 2's handler
/// reads it.
pub fn end_transition(kind: Kind) -> EndsIn {
    match kind {
        Kind::Start => EndsIn::Motion,
        Kind::Stop | Kind::Turn => EndsIn::Idle,
    }
}

/// The anim controller's mode (+0x54) as `UpdateNoMotion` (0x00A6BCC0) switches on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimMode {
    /// Mode 1: the pause.
    Idle,
    /// Mode 2: the walk and run loops.
    Motion,
    /// Mode 4, 8 or 0x10: a start, stop or turn clip ([`Kind`]).
    Transition(Kind),
}

/// What `UpdateNoMotion` (0x00A6BCC0) does in a frame whose move flags have no motion bit
/// ([`crate::ai::movement::MoveFlags::moves`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoMotion {
    /// Nothing.
    Stay,
    /// `SetMode(8, 0)`: the stop (`OnEnterStopMode` 0x00A6B760, from mode 2 or 4, plays `EnterStop` 0x00A6AD50).
    Stop,
    /// `SetMode(1, 0)`: the pause (`OnEnterIdleMode` 0x00A6B6C0: `EnterIdle` 0x00A6ABF0 and the clip held let go,
    /// `ClearTransition` 0x00A6A2B0).
    Idle,
    /// `SetMode(0x10, 0)`: the standing turn (`OnEnterTurnMode` 0x00A6B780, from mode 1, plays `EnterTurnInPlace`
    /// 0x00A6AFF0).
    Turn,
    /// `DeactivateWhenFaded` (0x00A69DF0, the tail jump at 0x00A6BD23): the tree's weights zeroed and the controller
    /// made inactive once the tree has faded.
    Fade,
}

/// `MovementAnimController::UpdateNoMotion` (0x00A6BCC0), by the anim controller's `mode` (+0x54) and the controller's
/// `state` it was told (+0x13C):
/// - the loops (2): in state 3 the stop (0x00A6BCCB), in any other the pause (0x00A6BD76);
/// - a start (4): the stop, unless the start clip has locked it (`start_locked`, +0x6E: its event 23 until its 24,
///   0x00A6BCE8);
/// - the pause (1): out of combat (`combat`, the combat byte +0x6C), with a turn bit in the flags (`turning`, `TEST
///   [+0x40], 0xC` at 0x00A6BD08) and in state 4, the standing turn; else `DeactivateWhenFaded`;
/// - a stop (8) or a turn (0x10): the pause in state 0 (0x00A6BD50, 0x00A6BD6B), else nothing.
///
/// Mode 8 first stops the loops once the tree's `paramMotion` weight is under 1e-6 (`AnimBase::GetWeight` 0x00A5EFA0
/// against the float at 0x00B59AB8, then `StopLeafClips` 0x00A69AA0), whatever the state: Paragon keeps no such weight,
/// and the app stops the loops as the creature leaves its walk (movement/walk.rs).
pub fn update_no_motion(mode: AnimMode, state: Motion, combat: bool, turning: bool, start_locked: bool) -> NoMotion {
    match mode {
        AnimMode::Motion if state == Motion::Stopping => NoMotion::Stop,
        AnimMode::Motion => NoMotion::Idle,
        AnimMode::Transition(Kind::Start) if start_locked => NoMotion::Stay,
        AnimMode::Transition(Kind::Start) => NoMotion::Stop,
        AnimMode::Idle if !combat && turning && state == Motion::Turning => NoMotion::Turn,
        AnimMode::Idle => NoMotion::Fade,
        AnimMode::Transition(Kind::Stop | Kind::Turn) if state == Motion::Idle => NoMotion::Idle,
        AnimMode::Transition(Kind::Stop | Kind::Turn) => NoMotion::Stay,
    }
}

/// A transition clip under way: its kind, its anim_base row (`MovementAnimController` +0x5C) and `node`, where the
/// app's animation graph plays it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held<N = ()> {
    pub kind: Kind,
    pub row: i32,
    pub node: N,
}

#[cfg(test)]
mod tests;
