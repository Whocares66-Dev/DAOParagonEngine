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
