//! A cut's clock: the real seconds a cut has played, shown on the cut's own frames.
//!
//! The player's update hands the clock the frame's seconds (the frame clock's, which neither the world timer's stop nor
//! the game's pause touches: `GameModeCutscene::Update` 0x00692C60, `GameModeDialog::Update` 0x0068DDD0). In order,
//! each update:
//! 1. the first two updates add nothing (a warm-up), the first stepping with `playAll` clear;
//! 2. a pending jump to a skip marker moves the seconds up to it, the actions to be stopped and the step to pass over
//!    what sounds;
//! 3. the frame shown is the nearest to the seconds, held at the last frame the first time it is reached (the cut has
//!    ended), and the time shown is that frame over the frames a second.
//!
//! `CutscenePlayer::Update` 0x007E3D30, state 3; the fields are the player's +0x4, +0xC, +0x10, +0x14, +0x18, +0x114
//! and +0x1B0.

/// A cut player's clock (`CutscenePlayer::Update` 0x007E3D30, state 3 while the area's chunk queue is empty).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    /// The seconds played (+0x10).
    acc: f32,
    /// The time shown, a whole number of frames (+0xC).
    t: f32,
    /// The last frame has been reached (+0x18).
    ended: bool,
    /// Which of the first two updates has run (+0x114).
    warm_up: WarmUp,
    /// The frames a second (+0x4).
    fps: f32,
    /// The last frame (+0x14).
    last_frame: i32,
    /// A skip marker the next update jumps to (+0x1B0, 0 for none).
    jump_target: f32,
}

/// The half added to the seconds' frames to take the nearest frame: the double 0.5 at 0x00AE70F8 (0x007E438C).
const HALF_FRAME: f64 = 0.5;

/// The clock's warm-up (+0x114: 0, 1, 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WarmUp {
    /// No update yet: the next steps by none with `playAll` clear (0x007E43CC).
    First,
    /// One update made: the next steps by none, `playAll` set (0x007E42D9).
    Second,
    /// Every later update adds the frame's seconds (0x007E42EB).
    Running,
}

/// What one update of the clock answers: the seconds `Step` goes through, its `playAll` flag (0x007E43F8), and whether
/// the update made a jump to a skip marker (every actor's actions stopped and the speaking count cleared first,
/// 0x007E4306 not taken).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockStep {
    pub dt: f32,
    pub play_all: bool,
    pub jumped: bool,
}

impl Clock {
    /// The clock of a cut loaded (`CutscenePlayer::Load` 0x007E1910): the last frame is the frames a second times the
    /// run time, truncated (`_ftol2_sse` at 0x007E1B27).
    pub fn new(fps: f32, run_time: f32) -> Self {
        Self {
            acc: 0.0,
            t: 0.0,
            ended: false,
            warm_up: WarmUp::First,
            fps,
            last_frame: (fps * run_time) as i32,
            jump_target: 0.0,
        }
    }

    /// The time shown, in seconds of the cut.
    pub fn time(&self) -> f32 {
        self.t
    }

    /// The seconds played.
    pub fn seconds(&self) -> f32 {
        self.acc
    }

    /// Whether the last frame has been reached.
    pub fn has_ended(&self) -> bool {
        self.ended
    }

    /// The frames a second.
    pub fn fps(&self) -> f32 {
        self.fps
    }

    /// One update (state 3, 0x007E42BB). From the second update on, a jump target above the seconds makes them the
    /// target and steps with `playAll` clear; the target is then cleared (0x007E4377). The frame shown is the nearest
    /// to the seconds (`ftol(acc * fps + 0.5)`, 0x007E438C); until the clock has ended a frame at or past the last is
    /// the last, and the clock ends there (0x007E439F, 0x007E43A6). Once it has ended nothing clamps it: a cut held at
    /// its end (a line's) runs on past its last frame. The step's seconds are the time shown less the time before
    /// (0x007E43C1).
    pub fn update(&mut self, dt: f32) -> ClockStep {
        let dt = match self.warm_up {
            WarmUp::First => {
                self.warm_up = WarmUp::Second;
                return ClockStep {
                    dt: 0.0,
                    play_all: false,
                    jumped: false,
                };
            }
            WarmUp::Second => {
                self.warm_up = WarmUp::Running;
                0.0
            }
            WarmUp::Running => dt,
        };
        self.acc += dt;
        let jumped = self.acc < self.jump_target;
        if jumped {
            self.acc = self.jump_target;
        }
        self.jump_target = 0.0;
        // `fld [acc]; fmul [fps]; fadd qword [0x00AE70F8]; call _ftol2_sse` (0x007E4386..0x007E4392): the product and
        // the half on the x87 stack, never rounded to a float, the sum truncated.
        let mut frame = (f64::from(self.acc) * f64::from(self.fps) + HALF_FRAME) as i32;
        if !self.ended && frame >= self.last_frame {
            frame = self.last_frame;
            self.ended = true;
        }
        let t = frame as f32 / self.fps;
        let step = t - self.t;
        self.t = t;
        ClockStep {
            dt: step,
            play_all: !jumped,
            jumped,
        }
    }

    /// Part of `CutscenePlayer::SeekToNextSkipMarker` (0x007CF2E0): the first marker (the skip markers' starts, in
    /// order) the seconds have not reached (`acc < marker`, 0x007CF31A) becomes the jump target, and the next update
    /// goes there; false when there is none, the target left as it was.
    pub fn seek_to_next_skip_marker(&mut self, markers: &[f32]) -> bool {
        match markers.iter().copied().find(|&m| self.acc < m) {
            Some(m) => {
                self.jump_target = m;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::DEFAULT_FPS;
    use crate::conversation::cutscene::tests_support::FRAME;
    use crate::conversation::cutscene::tests_support::SHORT;

    /// `Update` 0x007E4386..0x007E4392: the frame is ftol(acc * fps + 0.5) worked on the x87 stack. At 30 frames a
    /// second, 0.35 s (the float 0.3499999940395355) is 10.4999998 frames, so frame 10; worked in floats the product
    /// rounds to 10.5 and the frame would be 11.
    #[test]
    fn update_0x007e4386_rounds_to_the_frame_unrounded_by_floats() {
        let mut clock = Clock::new(30.0, 10.0);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(0.35);
        assert_eq!(clock.time(), 10.0 / 30.0);
    }

    /// Fixture: no seconds.
    const NONE: f32 = 0.0;
    /// Fixture: the frames a second of the seek tests' cut.
    const SEEK_FPS: f32 = 30.0;
    /// Fixture: the run time of the seek tests' cut.
    const SEEK_RUN_TIME: f32 = 10.0;
    /// Fixture: the first skip marker.
    const FIRST_MARKER: f32 = 2.0;
    /// Fixture: the second skip marker.
    const SECOND_MARKER: f32 = 5.0;
    /// Fixture: the markers.
    const MARKERS: [f32; 2] = [FIRST_MARKER, SECOND_MARKER];

    /// 0x007E43CC-0x007E43F3: the first update steps by none with `playAll` clear and adds none of the frame's seconds.
    #[test]
    fn the_first_update_steps_by_none_and_adds_nothing() {
        let mut clock = Clock::new(30.0, 10.0);
        let step = clock.update(0.5);
        assert_eq!(
            step,
            ClockStep {
                dt: 0.0,
                play_all: false,
                jumped: false
            }
        );
        assert_eq!((clock.acc, clock.t), (0.0, 0.0));
    }

    /// 0x007E42D9, 0x007E42EB: the second update steps by none with `playAll` set, and every later one adds the frame's
    /// seconds.
    #[test]
    fn the_second_update_adds_none_and_later_ones_add_the_frame() {
        let mut clock = Clock::new(10.0, 10.0);
        clock.update(0.5);
        let second = clock.update(0.5);
        assert_eq!((second.dt, second.play_all, clock.acc), (0.0, true, 0.0));
        clock.update(0.5);
        assert_eq!(clock.acc, 0.5);
        clock.update(0.25);
        assert_eq!(clock.acc, 0.75);
    }

    /// 0x007E4389-0x007E43C7: the frame is `ftol(seconds * fps + 0.5)`, so the nearest frame; the time shown is frame /
    /// fps, and the step's seconds are that time less the one before.
    #[test]
    fn the_time_shown_is_the_nearest_frame_and_the_step_goes_by_it() {
        let mut clock = Clock::new(10.0, 10.0);
        clock.update(0.0);
        clock.update(0.0);
        let first = clock.update(0.14);
        assert!((clock.t - 0.1).abs() < 1e-6, "1.4 frames show frame 1");
        assert!((first.dt - 0.1).abs() < 1e-6);
        let second = clock.update(0.02);
        assert!((clock.t - 0.2).abs() < 1e-6, "1.6 frames show frame 2");
        assert!((second.dt - 0.1).abs() < 1e-6);
        let third = clock.update(0.0);
        assert_eq!(third.dt, 0.0, "the same frame steps by none");
    }

    /// 0x007E439F, 0x007E43A6: the clock ends at the last frame, clamped there once; once ended no clamp is made, so a
    /// cut held at its end runs on past its last frame.
    #[test]
    fn the_clock_runs_past_the_end_once_ended() {
        let mut clock = Clock::new(30.0, 1.0);
        assert_eq!(clock.update(FRAME).dt, NONE, "the first update steps by none");
        assert_eq!(clock.update(FRAME).dt, NONE, "and the second");
        assert_eq!(clock.t, 0.0);
        let step = clock.update(FRAME).dt;
        assert!((clock.t - 0.5).abs() < 1e-6 && (step - 0.5).abs() < 1e-6);
        assert!(!clock.ended);
        clock.update(0.7);
        assert!(clock.ended, "at the last frame");
        assert!((clock.t - 1.0).abs() < 1e-6, "clamped to it the first time");
        clock.update(0.5);
        assert!(clock.t > 1.5, "once ended the time shown goes on past the last frame");
    }

    /// 0x007E4306, 0x007E436F: a jump target above the seconds becomes them, the step jumps with `playAll` clear, and
    /// the target is cleared so the next update plays on. The first update never jumps (0x007E43CC).
    #[test]
    fn a_jump_takes_the_clock_to_the_next_skip_marker() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        let first = clock.update(SHORT);
        assert!(
            !first.jumped && !first.play_all,
            "the first update steps by none, playAll clear"
        );
        let jump = clock.update(SHORT);
        assert!(jump.jumped && !jump.play_all, "the second update goes to the marker");
        assert!((clock.t - FIRST_MARKER).abs() < f32::EPSILON && (jump.dt - FIRST_MARKER).abs() < f32::EPSILON);
        let after = clock.update(FRAME);
        assert!(!after.jumped && after.play_all, "the target is cleared");
        assert!(
            clock.seek_to_next_skip_marker(&MARKERS),
            "the marker past the seconds is the second"
        );
        clock.update(SHORT);
        assert!((clock.t - SECOND_MARKER).abs() < f32::EPSILON);
        assert!(!clock.seek_to_next_skip_marker(&MARKERS), "none left past the second");
    }

    /// 0x007CF323, 0x007CF351: the first marker above the seconds, in order, is the target.
    #[test]
    fn the_next_skip_marker_is_the_first_above_the_seconds() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        clock.acc = 1.0;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.jump_target, FIRST_MARKER);
        clock.acc = 3.0;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.jump_target, SECOND_MARKER, "a marker passed is not a target");
    }

    /// 0x007CF323: strictly less-than, so a marker the seconds sit on is passed for the next.
    #[test]
    fn a_skip_marker_the_seconds_sit_on_is_passed() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        clock.acc = FIRST_MARKER;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.jump_target, SECOND_MARKER);
        clock.acc = SECOND_MARKER;
        assert!(
            !clock.seek_to_next_skip_marker(&MARKERS),
            "the last marker reached leaves none"
        );
    }

    /// 0x007CF38C: with no marker above the seconds, or none at all, the answer is false and the target is not written.
    #[test]
    fn with_no_skip_marker_left_the_target_stays() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        assert!(!clock.seek_to_next_skip_marker(&[]), "no markers at all");
        assert_eq!(clock.jump_target, 0.0);
        clock.acc = 1.0;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        clock.acc = 6.0;
        assert!(!clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.jump_target, FIRST_MARKER, "the earlier target stays");
    }

    /// 0x007E1B27: the last frame is truncated, not rounded: 0.99 s at 30 frames a second ends at frame 29, and 1.99 s
    /// at 24 at frame 47 (47.76).
    #[test]
    fn the_last_frame_is_truncated() {
        let mut clock = Clock::new(30.0, 0.99);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(0.97);
        assert!(clock.ended, "frame 29 (0.9667 s) is the last");
        assert!((clock.t - 29.0 / 30.0).abs() < 1e-6);
        let mut clock = Clock::new(24.0, 1.99);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(1.99);
        assert!(clock.ended);
        assert!((clock.t - 47.0 / 24.0).abs() < 1e-6);
    }

    /// 0x007E1A94: a file without a run time ends at frame 0, on the second update.
    #[test]
    fn a_file_without_a_run_time_ends_at_frame_zero() {
        let mut clock = Clock::new(30.0, 0.0);
        clock.update(0.0);
        assert!(!clock.ended, "the first update shows no frame");
        clock.update(0.0);
        assert!(clock.ended);
        assert_eq!(clock.t, 0.0);
    }

    /// 0x007E1AEB: a file without a rate runs at 30 frames a second: frame 29 of a one-second cut is not the last,
    /// frame 30 is.
    #[test]
    fn a_file_without_a_rate_runs_at_30_frames_a_second() {
        let mut clock = Clock::new(DEFAULT_FPS as f32, 1.0);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(0.96);
        assert!(!clock.ended, "frame 29 of 30");
        clock.update(0.04);
        assert!(clock.ended);
        assert!((clock.t - 1.0).abs() < 1e-6);
    }

    /// 0x007E4306 taken, 0x007E437E: a jump target at or below the seconds is no jump, and it is cleared all the same,
    /// so a later update does not go back to it.
    #[test]
    fn a_jump_target_behind_the_seconds_is_cleared_without_a_jump() {
        let mut clock = Clock::new(10.0, 10.0);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(1.0);
        // The marker at 1.5 is ahead when asked for, and behind once the frame's seconds are added.
        assert!(clock.seek_to_next_skip_marker(&[1.5]));
        let step = clock.update(1.0);
        assert!(!step.jumped && step.play_all);
        assert!((clock.acc - 2.0).abs() < 1e-6, "the seconds are not the target");
        let later = clock.update(0.1);
        assert!(!later.jumped && later.play_all);
        assert!((clock.acc - 2.1).abs() < 1e-6);
    }
}
