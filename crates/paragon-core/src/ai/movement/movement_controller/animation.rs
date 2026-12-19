//! Pace, clip selection, and per-frame animation inputs.

use super::MovementController;
use crate::ai::movement::frame_step::StopClip;
use crate::ai::movement::transition::{self, Kind, turns_left};
use crate::ai::movement::{self, Motion};
use crate::math::Vec3;

impl<N> MovementController<N> {
    /// The clip `StopClipTravelLeft` and `StopTriggerGuard` measure (`GetTransitionClipId` 0x00A69BA0 with argument 0,
    /// called at 0x00A636E5 and 0x00A6ACFE): while a stop clip is held (mode 8) its row (+0x5C), else the stop the clips
    /// last named (+0x60); none for none or the pause. The start-stop global is on and the strafing byte off.
    fn travel_query_row(&self) -> Option<i32> {
        let (mode, playing) = match self.anim.held() {
            Some(held) if held.kind == Kind::Stop => (transition::ANIM_MODE_STOP, held.row),
            _ => (0, 0),
        };
        let id = transition::get_transition_clip_id(true, false, false, mode, playing, self.anim.stop_row());
        (id != 0).then_some(id)
    }

    /// `MovementController::StopClipTravelLeft` (0x00A636B0) of a drawn creature whose animation holds `clips`: the clip
    /// the chooser names ([`Self::travel_query_row`]) on its node of the active tree, from its start (0x00A636E5, the
    /// time 0); with none named, while stopping (state 3, 0x00A636FD) the root motion's clip at its own time
    /// (0x00A63704..0x00A6370C); else none. A named row with no node in the tree is no clip (0x00A63714): the root
    /// motion's is not asked then. The distance is [`transition::stop_clip_travel_left`]'s, 0 unless the speed is above
    /// 0. Callers that know visibility (`+0x74`) should use [`Self::stop_clip_travel_left_for`].
    pub fn stop_clip_travel_left(&self, clips: &dyn StopClip) -> f32 {
        self.stop_clip_travel_left_for(true, clips)
    }

    /// Part of `MovementController::StopClipTravelLeft` (0x00A636B0): the stop clip's travel remaining when `drawn`
    /// (`MovementController::visible`, byte +0x74) is set and `speed > 0.0`, returning `0.0` immediately without
    /// querying `clips` otherwise.
    pub fn stop_clip_travel_left_for(&self, drawn: bool, clips: &dyn StopClip) -> f32 {
        if !drawn || self.speed.is_nan() || self.speed <= 0.0 {
            return 0.0;
        }
        let clip = match self.travel_query_row() {
            Some(row) => clips.row_clip(row),
            None if self.motion == Motion::Stopping => clips.root_clip(),
            None => None,
        };
        transition::stop_clip_travel_left(drawn, self.speed, clip)
    }

    /// While following a path (states 1 and 2), the guard and travel use the same row and playhead.
    pub(in crate::ai::movement) fn named_stop_clip(&self, clips: &dyn StopClip) -> Option<(Vec3, Option<Vec3>)> {
        self.travel_query_row().and_then(|row| clips.row_clip(row))
    }

    /// `MovementAnimController::StopTriggerGuard` (0x00A6ACF0) of a creature whose animation holds `clips`: a quarter of
    /// the end translation's length ([`transition::stop_trigger_guard`]) of the clip the chooser names
    /// ([`Self::travel_query_row`]) on its node of the active tree (`GetNodeById` 0x00A5E390), 0 with none.
    pub fn stop_trigger_guard(&self, clips: &dyn StopClip) -> f32 {
        let end = self.named_stop_clip(clips).map(|(end, _)| end);
        transition::stop_trigger_guard(end)
    }

    /// `MovementController::SlopeFactor` (0x00A63450): the slope factor (+0xD8) set to 1 (0x00A63459), then, in state 2
    /// (a run: moving and running) with the combat flag (+0xF9, `combat_speed`, `SetCombatSpeed` 0x00A631D0) clear, to
    /// [`movement::slope_factor`] of the ground's `normal` and the `heading`; answers `step` times it, as a float
    /// (0x00A634DA).
    pub fn slope_factor(&mut self, step: f32, normal: Vec3, heading: Vec3, combat_speed: bool) -> f32 {
        let factor = if self.motion == Motion::Moving && self.running && !combat_speed {
            movement::slope_factor(normal, heading)
        } else {
            1.0
        };
        self.slope = Some(factor);
        step * factor
    }

    /// The apr_base column `GetSpeed` (0x00A63120) reads this controller's wanted speed from in its moving states: by
    /// the combat flag `combat_speed` (+0xF9), its move target (+0xF8) and its run (state 2) or walk (state 1).
    /// States 0, 3 and 4 skip the table read (jump table at 0x00A631B0).
    pub fn speed_column(&self, combat_speed: bool) -> Option<movement::SpeedColumn> {
        (self.motion == Motion::Moving)
            .then(|| movement::SpeedColumn::of(self.running, combat_speed, self.move_target.is_some()))
    }

    /// Setting off (`MovementAnimController::UpdateMotion`'s mode 4, `EnterStart` 0x00A6AE30, with the controller's
    /// `SetState(1)`): the stop clip named is forgotten, the standing ask dropped, the loops' phase zeroed before the
    /// start clip's event 26 may set it (0x00A6B710); the start's lock is left to the clips' events
    /// (`OnEnterStartMode` 0x00A6B710 never clears +0x6E).
    pub fn set_off(&mut self) {
        self.set_state(Motion::Moving);
        self.anim.enter_start_mode();
        self.turning = None;
    }

    /// The start clip a creature sets off with (`EnterStart` 0x00A6AE30): its row and yaw scale
    /// ([`movement::transition::start_row`]) by the angle between the move direction and the facing
    /// (`Vector3::AngleBetween` 0x004D4C90 of the anim input's +0xF0 and +0x110, no test for a zero direction) and the
    /// side the facing turns to reach it (the turn bit 4 of `ComputeMoveFlags` 0x00A6A0B0), the run's start where
    /// `running` (`IsRunSpeed` 0x00A69C70 of the input's target speed). The move direction is the one this frame's step
    /// has just left (`FollowPath` 0x00A64350 stores it at +0x80 before `UpdateAnimController` 0x00A63CE0 pushes it;
    /// the drive's is the one it gave), not a prediction of the step: the anim controller's update, which enters the
    /// start, runs after the step.
    ///
    /// The row is chosen by the move flags (`ComputeMoveFlags` 0x00A6A0B0 out of the strafe): none with no speed (no
    /// motion bit, so `EnterStart` falls to `EndTransition` 0x00A6BF70, the loops); the backward start, row 86, where
    /// the move direction's dot with the desired facing is not above 0 (bit 2, tested first at 0x00A6AE6C); else the
    /// forward rows.
    pub fn start_clip(&self, running: bool) -> Option<(i32, f32)> {
        let way = self.move_dir.extend(0.0);
        if self.speed.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return None;
        }
        if way.dot(self.desired_facing).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return Some((movement::transition::START_BACKWARD_ROW, movement::transition::UNSCALED));
        }
        Some(movement::transition::start_row(
            self.orientation.angle_between(way),
            turns_left(self.orientation, way),
            running,
        ))
    }

    /// The speed after this frame: 0 at once out of states 1 and 2 (states 3 and 4 zero it,
    /// `MovementController::Update` 0x00A644E0; state 0 by `SetState`); with a way to go, `UpdateSpeed` (0x00A635D0,
    /// [`movement::update_speed`]) toward `pace`, by the dot of last frame's move direction (+0x7C) and desired facing
    /// (+0x8C). A mover in state 1 whose path was dropped by a retarget (`StopMovement(false)`, 0x006A9430) keeps its
    /// speed: `Update` calls `FollowPath`, which calls `UpdateSpeed`, only with a path point. `UpdateSpeed` writes
    /// `pace` as the target speed (+0xE4, 0x00A635F3) before it moves the speed toward it.
    ///
    /// The speed is the pace at once where the creature is `drawn` (the byte +0x74, 0x00A635F9) and its anim controller
    /// is in its start (mode 4, 0x00A63603): a start clip held from an earlier frame. The start a creature sets off
    /// with is entered by the anim controller's update (`UpdateMotion` 0x00A6BD80), which runs after `FollowPath` in
    /// the controller's update (`UpdateAnimController` 0x00A63CE0 is called after it in 0x00A644E0): the frame a run
    /// sets off in eases its speed up from standing, and the next takes the pace whole.
    pub fn step_speed(&mut self, moving: bool, pace: f32, ms: i32, drawn: bool) {
        let starting = drawn && self.anim.holds(movement::transition::Kind::Start);
        if self.motion != Motion::Moving {
            self.speed = 0.0;
        } else if moving {
            self.target_speed = pace;
            // 0x00A63639..0x00A63661: test the sign after rounding the horizontal dot's products.
            let alignment = self.move_dir.dot(self.desired_facing.xy());
            self.speed = movement::update_speed(self.speed, pace, ms, starting, alignment);
        }
    }

    /// The target speed given to the anim controller (`PushAnimInput` 0x00A63520, input +0x58, from +0xE4) and taken by
    /// `SetInput` (0x00A6B180): the one its input held is kept as last frame's (+0xD8, 0x00A6B1DB..0x00A6B1E1) and this
    /// frame's written (+0x138, 0x00A6B232..0x00A6B235). Answers last frame's.
    pub fn push_anim_target(&mut self) -> f32 {
        self.anim.push_target_speed(self.target_speed)
    }

    /// `MovementController::PushAnimInput` (0x00A63520): with an anim controller (`animated`, the byte +0x74 tested at
    /// 0x00A6352C; none, nothing is pushed), the input `MovementAnimController::SetInput` (0x00A6B180) takes: the
    /// creature's position (its height `z` here, the last input's kept as the previous one), the move direction
    /// (+0x80), the desired facing (+0x90), the facing (+0xA0), and the speed times the slope factor (+0xE0 x +0xD8,
    /// 0x00A63536..0x00A6353F; a factor not yet computed is 1). The strafe byte (+0x6F) is set after `SetInput` from
    /// the anim controller's combat byte (+0x6C, `combat`) and the controller's move target (+0xF8): both, or not
    /// (0x00A635AA..0x00A635C2). The target speed of the same input is [`Self::push_anim_target`]'s, pushed earlier in
    /// the frame after the target speed's only writer.
    ///
    /// Not carried: the distance to the path's end (+0xE8 to the input's +0x50, 0x00A6357A), which the stop clip is
    /// given straight from the walk; the ground normal (+0xB0 to the input's +0x40, 0x00A6358D), which no reader
    /// Paragon has takes; and the zero at the input's +0x5C (0x00A63598): `SetInput` copies the input's +0x00..+0x58
    /// and nothing past it (its last load is +0x58 at 0x00A6B232).
    pub fn push_anim_input(&mut self, animated: bool, z: f32, combat: bool) -> Option<movement::MoveInput> {
        if !animated {
            return None;
        }
        let input = movement::MoveInput {
            move_direction: self.move_dir.extend(0.0),
            desired_facing: self.desired_facing,
            facing: self.orientation,
            speed: self.speed * self.slope.unwrap_or(1.0),
            z,
            previous_z: self.anim.z,
            strafing: combat && self.move_target.is_some(),
        };
        self.anim.z = z;
        Some(input)
    }

    /// `MovementController::UpdateAnimController` (0x00A63CE0): the anim input pushed ([`Self::push_anim_input`],
    /// 0x00A63CE9), then, only with an anim controller (`animated`, the byte +0x74 tested again at 0x00A63CEE), its
    /// `Update` (0x00A6BF00) with the flags it acts on ([`movement::anim_move_flags`]: none in states 0 and 3) kept
    /// (`Self::update_anim_flags`). Without one nothing is pushed or updated. Answers the input pushed.
    ///
    /// `Update`'s argument is the frame's whole milliseconds (the frame's +0x30, 0x00A63CF4), which only its weights
    /// take (`UpdateMotionWeights` 0x00A6B7A0 for the run's lean, `ComputeRunLean` 0x00A6A9A0): those are run by the
    /// walk with the input answered here and the same time ([`movement::motion::update_motion_weights`]), so no time is
    /// taken here.
    pub fn update_anim_controller(&mut self, animated: bool, z: f32, combat: bool) -> Option<movement::MoveInput> {
        // With no anim controller there is no active byte (+0x70 null, so `SetState` tells none, 0x00A6381D): none is
        // kept.
        if !animated {
            self.anim.active = false;
        }
        let input = self.push_anim_input(animated, z, combat)?;
        self.anim.update_flags(movement::anim_move_flags(self.motion, &input));
        Some(input)
    }

    /// Part of `MovementAnimController::UpdateNoMotion` (0x00A6BCC0, [`movement::transition::update_no_motion`]) (the
    /// controller's inputs) for this controller, by its anim controller's mode, its state, the start's lock (+0x6E),
    /// the combat byte (+0x6C) and the turn bits of the frame's `flags` (+0x40).
    pub fn update_no_motion(&self, flags: &movement::MoveFlags) -> movement::transition::NoMotion {
        movement::transition::update_no_motion(
            self.anim.mode().kind(),
            self.motion,
            self.anim.combat,
            flags.turning(),
            self.anim.start_locked,
        )
    }
}
