//! The physics scene's own rules that need no scene (`Physics::PhysicsScene`): which segment
//! `Physics::PhysicsScene::RaycastAllSegment` (0x0082E420) casts at all, and the scene's clock ([`SceneClock`]), which
//! steps its cloth, its physics particles and its trigger reports. The host owns the scene and does the casting.

/// The squared length a segment must pass for `RaycastAllSegment` to cast it (the float at 0x00B26DD8, compared at
/// 0x0082E4B7).
pub const SEGMENT_MIN_SQUARED: f32 = 1e-6;

/// Whether `Physics::PhysicsScene::RaycastAllSegment` (0x0082E420) casts the segment from `from` to `to` at all: its
/// squared length is above [`SEGMENT_MIN_SQUARED`] (0x0082E4BD-0x0082E4C4), else nothing is cast and the hits stay as
/// they were. The ends' f32 differences (`SUBPS` at 0x0082E485) are squared and summed on the x87 stack and the sum
/// stored as an f32 (0x0082E4A9) before the compare: one rounding, as the f64 sum's here. An unordered compare (a NaN
/// length) takes the `JP` at 0x0082E4C0 and is cast. The length's own test against the same float (0x0082E4E4) then
/// always passes: a squared length above 1e-6 has a root above 1e-3.
pub fn raycast_all_segment_casts(from: [f32; 3], to: [f32; 3]) -> bool {
    let [x, y, z]: [f64; 3] = std::array::from_fn(|i| f64::from(to[i] - from[i]));
    let squared = (z * z + x * x + y * y) as f32;
    // The exe's compare sends a NaN on to the cast.
    squared > SEGMENT_MIN_SQUARED || squared.is_nan()
}

/// `Physics::PhysicsScene::s_maxTimestep` (0x00C127F0, the float 0.033333335): the substep the scene's constructor
/// (0x0082DA80, at 0x0082DE1F) hands PhysX's `setTiming`, 1/30 s.
pub const MAX_TIMESTEP: f32 = 1.0 / 30.0;

/// `Physics::PhysicsScene::s_maxIterations` (0x00C127F4, the int 1): the most substeps the constructor (at 0x0082DE3C)
/// lets PhysX take in one `simulate`.
pub const MAX_ITERATIONS: u32 = 1;

/// The longest elapsed time `PhysicsScene::Simulate` (0x0082CCC0) hands the scene: a frame's time above it is passed as
/// it (the one-step path at 0x0082D02C, `dt > 1.0f` then 1.0f).
pub const LONGEST_ELAPSED: f32 = 1.0;

/// The physics scene's clock: `PhysicsScene::Simulate` (0x0082CCC0) once a frame, the physics timer's delta handed to
/// `NxScene::simulate`, under the timing the constructor (0x0082DA80) set: [`MAX_TIMESTEP`] substeps, at most
/// [`MAX_ITERATIONS`] of them a call, fixed (`s_accumulateTimeSteps`, 0x00C398C9, is 0 with no writer, so the method
/// is `NX_TIMESTEP_FIXED` and `Simulate` takes its one-step path). The scene's cloth, its physics particles and its
/// trigger reports advance on these substeps alone: at more than 30 frames a second a substep comes on some frames and
/// not others, at fewer they run slow.
///
/// INFERRED (#169): how PhysX 2.8.1 (a DLL the exe only loads, outside the decompile) cuts the time under
/// `NX_TIMESTEP_FIXED` is taken from its documentation: the time handed in is added to what was left, as many whole
/// substeps as there are, up to `maxIter`, are taken, and a substep's fraction is carried to the next call; the whole
/// substeps past `maxIter` are taken to be dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneClock {
    /// The time handed in and not yet stepped, less than a substep between calls.
    owed: f32,
}

impl SceneClock {
    /// One frame's `Simulate`: `elapsed` is the physics timer's delta, `paused` the scene's pause
    /// (`PhysicsScene::Pause` 0x00821030, which `CClientExoApp::SetWorldClocksStopped` 0x005D5540 calls while the
    /// world's clocks stand: a pause, a script cutscene's hold), which hands the scene 0. The substeps of
    /// [`MAX_TIMESTEP`] the scene takes now.
    pub fn simulate(&mut self, elapsed: f32, paused: bool) -> u32 {
        // 0x0082D055–0x0082D062: an unordered elapsed survives the cap.
        // f32::min would replace NaN with a full second instead.
        let elapsed = if paused {
            0.0
        } else if elapsed > LONGEST_ELAPSED {
            LONGEST_ELAPSED
        } else {
            elapsed
        };
        self.owed += elapsed;
        let whole = (self.owed / MAX_TIMESTEP) as u32;
        let taken = whole.min(MAX_ITERATIONS);
        self.owed -= whole as f32 * MAX_TIMESTEP;
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `PhysicsScene`'s constructor 0x0082DA80 (0x0082DE1F, 0x0082DE3C): the scene steps by 1/30 s, one substep a call.
    #[test]
    fn the_scene_steps_by_a_thirtieth_one_substep_a_call() {
        assert_eq!(MAX_TIMESTEP.to_bits(), 0.033_333_335_f32.to_bits());
        assert_eq!(MAX_ITERATIONS, 1);
    }

    /// Whenever the frame is shorter than a substep, the scene shall take a substep only on the frame that brings what
    /// was handed in to a whole one, and carry the rest: at 60 frames a second, every other frame. [Simulate
    /// 0x0082CCC0, the one-step path at 0x0082D02C; NX_TIMESTEP_FIXED, inferred]
    #[test]
    fn at_sixty_frames_a_second_every_other_frame_steps() {
        let mut clock = SceneClock::default();
        let taken: Vec<u32> = (0..6).map(|_| clock.simulate(MAX_TIMESTEP / 2.0, false)).collect();
        assert_eq!(taken, [0, 1, 0, 1, 0, 1]);
    }

    /// Whenever a frame is longer than a substep, the scene shall take one substep alone and carry a substep's
    /// fraction: a frame of 3.6 substeps takes one, and its 0.6 comes due with the next frame's half. [Simulate
    /// 0x0082CCC0; s_maxIterations 0x00C127F4; NX_TIMESTEP_FIXED, inferred]
    #[test]
    fn a_long_frame_takes_one_substep_and_carries_the_fraction() {
        let mut clock = SceneClock::default();
        assert_eq!(clock.simulate(MAX_TIMESTEP * 3.6, false), 1);
        assert_eq!(clock.simulate(MAX_TIMESTEP * 0.5, false), 1);
        assert_eq!(clock.simulate(MAX_TIMESTEP * 0.25, false), 0);
    }

    /// While the world's clocks stand, the scene shall be handed no time and take no substep, keeping what it owed; a
    /// frame's time above a second is handed in as a second. [PhysicsScene::Pause 0x00821030 from SetWorldClocksStopped
    /// 0x005D5540; Simulate 0x0082CCC0 at 0x0082D02C]
    #[test]
    fn paused_the_scene_takes_no_substep_and_keeps_what_it_owed() {
        let mut clock = SceneClock::default();
        assert_eq!(clock.simulate(MAX_TIMESTEP * 0.75, false), 0);
        assert_eq!(clock.simulate(1.0, true), 0, "paused");
        assert_eq!(
            clock.simulate(MAX_TIMESTEP * 0.5, false),
            1,
            "the owed three quarters and the half"
        );
        let mut capped = SceneClock::default();
        capped.simulate(5.0, false);
        let mut second = SceneClock::default();
        second.simulate(LONGEST_ELAPSED, false);
        assert_eq!(capped, second);
    }

    /// `RaycastAllSegment` 0x0082E420, which `World::CollectRayHits` 0x00648BD0 forwards to: a segment whose squared
    /// length is the float at 0x00B26DD8 or less is not cast (0x0082E4BD-0x0082E4C4); a longer one is.
    #[test]
    fn raycast_all_segment_casts_only_a_segment_of_squared_length_above_1e_6() {
        assert!(
            !raycast_all_segment_casts([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]),
            "no length"
        );
        // 0.0005 long: squared 2.5e-7.
        assert!(!raycast_all_segment_casts([0.0; 3], [0.0005, 0.0, 0.0]));
        // 0.002 long: squared 4e-6.
        assert!(raycast_all_segment_casts([0.0; 3], [0.002, 0.0, 0.0]));
        assert!(raycast_all_segment_casts([0.0; 3], [0.0, -0.002, 0.0]));
        assert!(raycast_all_segment_casts([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0]));
    }

    /// The compare is of the whole squared length, all three axes summed (0x0082E48D-0x0082E4A7): a difference of
    /// 0.0007 on one axis falls short alone (4.9e-7) and the three together pass (1.47e-6).
    #[test]
    fn raycast_all_segment_sums_the_three_axes_squares() {
        assert!(!raycast_all_segment_casts([0.0; 3], [0.0007, 0.0, 0.0]));
        assert!(!raycast_all_segment_casts([0.0; 3], [0.0, 0.0, 0.0007]));
        assert!(raycast_all_segment_casts([0.0; 3], [0.0007, 0.0007, 0.0007]));
    }

    /// A squared length that stores as the float itself is not cast (`TEST AH,0x41` at 0x0082E4BD: equal falls
    /// through to 0x0082E4C2), the next length up is, and a NaN length is unordered, takes the `JP` at 0x0082E4C0
    /// and is cast.
    #[test]
    fn raycast_all_segment_does_not_cast_at_the_float_and_casts_a_nan_length() {
        let squared = |d: f32| (f64::from(d) * f64::from(d)) as f32;
        // The longest length whose square stores as the float or less, found from 0.001 by single steps.
        let mut at = 0.001_f32;
        while squared(at) > SEGMENT_MIN_SQUARED {
            at = f32::from_bits(at.to_bits() - 1);
        }
        while squared(f32::from_bits(at.to_bits() + 1)) <= SEGMENT_MIN_SQUARED {
            at = f32::from_bits(at.to_bits() + 1);
        }
        let above = f32::from_bits(at.to_bits() + 1);
        assert!(!raycast_all_segment_casts([0.0; 3], [at, 0.0, 0.0]));
        assert!(raycast_all_segment_casts([0.0; 3], [above, 0.0, 0.0]));
        assert!(raycast_all_segment_casts([0.0; 3], [f32::NAN, 0.0, 0.0]));
    }
}
