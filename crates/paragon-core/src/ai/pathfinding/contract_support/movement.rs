//! Movement controllers, frames, and animation fixtures.

use super::{Frame, Motion, MovementController, Stepped, UndrawnFrame, Vec2, Vec3};

/// The pace the mover's requirements walk a creature at, metres a second.
pub(crate) const PACE: f32 = 2.0;
/// One update of a frame at sixty a second, in the controller's whole milliseconds.
pub(crate) const FRAME_MS: i32 = 16;
/// The most updates a requirement waits for a walk or a turn to end.
pub(crate) const MOST_UPDATES: usize = 400;

/// No move target: the controller faces its way.
pub(crate) static NO_TARGET: fn(Vec3) -> Option<Vec3> = |_| None;

/// A controller given a path from its first point, about to walk to its second.
pub(crate) fn on_path(points: &[Vec3]) -> MovementController {
    MovementController {
        path: points.to_vec(),
        motion: Motion::Moving,
        next: 1,
        ..MovementController::default()
    }
}

/// The frame of a creature that is not drawn, at `position`, of `ms` milliseconds, at [`PACE`], out of combat, with no
/// move target.
pub(crate) fn undrawn(position: Vec3, ms: i32) -> UndrawnFrame<'static> {
    UndrawnFrame {
        ms,
        position,
        pace: PACE,
        in_combat: false,
        aim: &NO_TARGET,
    }
}

/// One update of a creature that is not drawn (`MovementController::Update` 0x00A644E0, the byte +0x74 clear): where it
/// stands after, or `None` when the controller had no state to update.
pub(crate) fn step_undrawn(c: &mut MovementController, at: Vec3, ms: i32) -> Option<Vec3> {
    let mut f = undrawn(at, ms);
    c.update_undrawn(&mut f).then_some(f.position)
}

/// Updates of [`FRAME_MS`] from `at` until the controller is idle: where the creature ends.
pub(crate) fn walk_out(c: &mut MovementController, mut at: Vec3) -> Vec3 {
    for _ in 0..MOST_UPDATES {
        match step_undrawn(c, at, FRAME_MS) {
            Some(next) => at = next,
            None => return at,
        }
    }
    panic!("the controller never came to rest: {:?} at {at:?}", c.motion);
}

/// The frame's record for a creature at `position` facing `orientation`: flat ground, [`PACE`], out of combat, not
/// drawn, no move target.
pub(crate) fn frame(position: Vec3, orientation: Vec3, ms: i32) -> Frame<'static> {
    Frame {
        ms,
        position,
        orientation,
        ground_normal: Vec3::Z,
        pace: PACE,
        in_combat: false,
        drawn: false,
        aim: &NO_TARGET,
    }
}

/// One frame's step of the controller (`MovementController::Update` 0x00A644E0's step, no stop clip asked): the record
/// after it.
pub(crate) fn step_frame<'a>(c: &mut MovementController, mut f: Frame<'a>) -> (Frame<'a>, Option<Stepped>) {
    let stepped = c.step_frame(&mut f, None);
    (f, stepped)
}

/// What a script, the host or the grid reads of a movement controller after a call: its state as the exe numbers it
/// (+0xF0: 0 idle, 1 walk, 2 run, 3 stopping, 4 turning in place), its move target, drive, speeds, path and facings,
/// and the two asks it leaves the host (a stop clip, a stamp).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) state: u8,
    pub(crate) move_target: Option<u32>,
    pub(crate) driven: bool,
    pub(crate) speed: f32,
    pub(crate) target_speed: f32,
    pub(crate) waypoints: usize,
    pub(crate) next: usize,
    pub(crate) direction: Option<Vec2>,
    pub(crate) desired_facing: Vec3,
    pub(crate) orientation: Vec3,
    pub(crate) turn_asked: Option<Vec3>,
    pub(crate) stop_clip_asked: bool,
    pub(crate) stamp_asked: bool,
}

/// The controller's state number as the exe holds it (+0xF0).
pub(crate) fn state_of<N>(c: &MovementController<N>) -> u8 {
    match c.motion {
        Motion::Idle => 0,
        Motion::Moving => 1 + u8::from(c.running),
        Motion::Stopping => 3,
        Motion::Turning => 4,
    }
}

/// What the controller shows after a call ([`Look`]).
pub(crate) fn look<N>(c: &MovementController<N>) -> Look {
    Look {
        state: state_of(c),
        move_target: c.move_target,
        driven: c.driven,
        speed: c.speed,
        target_speed: c.target_speed,
        waypoints: c.path.len(),
        next: c.next,
        direction: c.desired,
        desired_facing: c.desired_facing,
        orientation: c.orientation,
        turn_asked: c.turning,
        stop_clip_asked: c.stop_pending,
        stamp_asked: c.obstacle_due,
    }
}

/// A named situation: a controller in state `state` (0 to 4, as [`state_of`] numbers them) holding a move target
/// ([`MOVE_TARGET`]), driven, at [`WALKING`] speed and target speed, on a three-point path from its first point facing
/// +x, about to walk to its second.
pub(crate) fn walker_in(state: u8) -> MovementController {
    let (motion, running) = match state {
        0 => (Motion::Idle, false),
        1 => (Motion::Moving, false),
        2 => (Motion::Moving, true),
        3 => (Motion::Stopping, false),
        _ => (Motion::Turning, false),
    };
    MovementController {
        motion,
        running,
        move_target: Some(MOVE_TARGET),
        driven: true,
        speed: WALKING,
        target_speed: WALKING,
        path: vec![Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0)],
        next: 1,
        desired: Some(Vec2::X),
        desired_facing: Vec3::X,
        ..MovementController::default()
    }
}

/// The object id [`walker_in`]'s move target names.
pub(crate) const MOVE_TARGET: u32 = 7;
/// [`walker_in`]'s speed, metres a second.
pub(crate) const WALKING: f32 = 1.5;

/// The drive's ask (`Drive` 0x007A8C20: `SetMoving` at 0x007A8E7E with the drive's run flag), along +y.
pub(crate) fn drive_ask(run: bool) -> crate::ai::drive::Apply {
    crate::ai::drive::Apply {
        direction: Vec2::new(0.0, 1.0),
        facing: Vec2::new(0.0, 1.0),
        run,
    }
}

/// A clip of `kind` held by the controller's anim controller (a start, stop or turn clip playing), its row 3.
pub(crate) fn hold_transition(c: &mut MovementController, kind: crate::ai::movement::transition::Kind) {
    c.anim.set_mode(crate::ai::movement::anim_controller::Mode::Transition(
        crate::ai::movement::transition::Held { kind, row: 3, node: () },
    ));
}

/// The row of a stop clip a clip's event 25 named (`mov_stoprun`), in the drawn update's requirements.
pub(crate) const STOP_ROW: i32 = 74;
/// How far [`Clips`]'s stop clip carries the creature, metres; a quarter of it is its guard.
pub(crate) const STOP_TRAVEL: f32 = 1.2;

/// A drawn creature's movement animation, with or without a stop clip: what the controller's update asked of it (the
/// distances its stops and starts were entered with, the pauses entered, the clips cleared).
#[derive(Default)]
pub(crate) struct Clips {
    pub(crate) stop_clip: bool,
    pub(crate) carried: bool,
    pub(crate) stops: Vec<f32>,
    pub(crate) starts: Vec<f32>,
    pub(crate) idles: usize,
    pub(crate) cleared: usize,
}

impl crate::ai::movement::frame_step::StopClip for Clips {
    /// The stop clip of [`STOP_ROW`], [`STOP_TRAVEL`] long, where the creature has one.
    fn row_clip(&self, row: i32) -> Option<(crate::math::Vec3, Option<crate::math::Vec3>)> {
        (self.stop_clip && row == STOP_ROW).then_some((
            crate::math::Vec3::new(STOP_TRAVEL, 0.0, 0.0),
            Some(crate::math::Vec3::ZERO),
        ))
    }
    fn root_clip(&self) -> Option<(crate::math::Vec3, Option<crate::math::Vec3>)> {
        None
    }
}

impl crate::ai::movement::frame_update::MovementAnimation<u8> for Clips {
    fn animated(&self) -> bool {
        true
    }
    fn measures_stop_clip(&self) -> bool {
        true
    }
    fn combat_tree(&self) -> bool {
        false
    }
    fn root_motion_clip_held(&self) -> bool {
        self.carried
    }
    fn played_ms(&self, _: &u8) -> i32 {
        0
    }
    fn enter_start(
        &mut self,
        _: &mut MovementController<u8>,
        remaining: f32,
        _: f32,
    ) -> Option<crate::ai::movement::transition::Held<u8>> {
        self.starts.push(remaining);
        None
    }
    fn enter_stop(
        &mut self,
        controller: &MovementController<u8>,
        remaining: f32,
    ) -> Option<crate::ai::movement::transition::Held<u8>> {
        self.stops.push(remaining);
        if !self.stop_clip || controller.anim.stop_row() != STOP_ROW {
            return None;
        }
        self.carried = true;
        Some(crate::ai::movement::transition::Held {
            kind: crate::ai::movement::transition::Kind::Stop,
            row: STOP_ROW,
            node: CLIP_NODE,
        })
    }
    fn enter_turn_in_place(
        &mut self,
        _: &MovementController<u8>,
        _: crate::ai::movement::movement_controller::StandingTurn,
    ) -> Option<crate::ai::movement::transition::Held<u8>> {
        None
    }
    fn clear_transition(&mut self, _: &crate::ai::movement::transition::Held<u8>) {
        self.cleared += 1;
        self.carried = false;
    }
    fn resume_loops(&mut self, _: &mut crate::ai::movement::anim_controller::MovementAnimController<u8>, _: bool) {}
    fn enter_idle(&mut self) {
        self.idles += 1;
    }
    fn play_loops(
        &mut self,
        _: &mut MovementController<u8>,
        _: crate::ai::movement::MoveInput,
        _: crate::ai::movement::MoveFlags,
        _: i32,
    ) {
    }
}

/// One update of a drawn creature at `at` (`MovementController::Update` 0x00A644E0 with its anim controller): what it
/// answered and where the creature is after.
pub(crate) fn update_drawn(
    c: &mut MovementController<u8>,
    at: Vec3,
    clips: &mut Clips,
) -> (crate::ai::movement::frame_update::Updated, Vec3) {
    let mut f = Frame {
        drawn: true,
        ms: 33,
        ..frame(at, Vec3::Y, 33)
    };
    let updated = c.update(&mut f, Some(clips));
    (updated, f.position)
}

pub(crate) const CLIP_NODE: u8 = 7;
