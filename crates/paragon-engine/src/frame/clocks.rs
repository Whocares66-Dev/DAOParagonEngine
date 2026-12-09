//! The frame, world, and animation clocks.

use bevy::prelude::*;

/// The frame clock (`EclipseGame` +0xB4, an `ITimer`) as the context of Bevy's `Time<Frame>`: `FrameStep` (0x004025C0)
/// updates it once a frame, after `CClientExoApp::FrameUpdate` and before the animation manager's update, by the real
/// time since its last update (`ITimer::Update` 0x004CB160, from `Clock::Microseconds`, with no cap), and nothing
/// pauses it. Its step therefore spans the last frame's drawing and this frame's update: what reads it before
/// [`FrameStepSet`](super::FrameStepSet) reads the step the frame before left (`FrameUpdate` reads the clock at
/// 0x005D759B, before `FrameStep` at 0x00412FD4), what reads it after the step made this frame.
///
/// Its readers before the set are the mode's update (`CClientExoApp::FrameUpdate` 0x005D7560 passes
/// `GameModeController::Update` the clock's step, slot 8 at 0x005D759B, to the call at 0x005D75BA): the game's pause
/// stops only the world timer (`WorldTimer::Advance` 0x00A35A10 is jumped over at 0x005D757E while `pausedFlag` is
/// set), so the mode's countdowns run while paused: the cursor's pick (+0x6E4) and the post-cutscene filter in
/// `GameModeExplore::Update` (0x00712F90), the camera, the roof fade, the sound's update and the time scale's fade. On
/// the world's clock, a pause froze the pick, and a paused training step's move click found no ground (#519).
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    /// When `FrameStep` last updated the clock, or before its first update when the clock was made: `ITimer::ITimer`
    /// (0x004CB130) stamps `Clock::Microseconds`, so the first update steps by the time since.
    last: std::time::Instant,
    /// The instant the next update reads in place of the machine's clock, taken by it: a test's.
    pub next: Option<std::time::Instant>,
}

impl Frame {
    /// The clock made at `at` (`ITimer::ITimer` 0x004CB130: its stamp the machine's clock then, its step and total 0).
    pub fn made_at(at: std::time::Instant) -> Self {
        Self { last: at, next: None }
    }
}

impl Default for Frame {
    /// The clock made now.
    fn default() -> Self {
        Self::made_at(std::time::Instant::now())
    }
}

/// The animation manager's clock (`AnimationManager::Update` 0x0080E280, which `FrameStep` 0x004025C0 calls with the
/// frame clock's total once the frame clock is updated) as the context of Bevy's `Time<Animation>`: the `Time`'s step
/// is the game step (`GetFrameDelta(true)` 0x00810340), `min(frame, 0.1) x scale`, and 0 while the manager is paused;
/// the context keeps the pause-independent step (`GetFrameDelta(false)`), the same product, which the pause leaves
/// running, for an object with the real clock's flag 0x2000 (`Object::GetFrameDelta` 0x005502D0).
#[derive(Debug, Default, Clone, Copy)]
pub struct Animation {
    /// The pause-independent step, seconds.
    pause_independent: f32,
}

impl Animation {
    /// The step that runs under the manager's pause (`GetFrameDelta(false)` 0x00810340), seconds, none below 0 (the
    /// clocks' readers take no step back).
    pub fn pause_independent_secs(self) -> f32 {
        self.pause_independent.max(0.0)
    }
}

/// Holds of the world's clock that are not the game's pause: the app's own, for what the exe gates otherwise.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct ClockHolds {
    /// The party picker is up: its mode has no world pass (slot 18, the false stub 0x005C5E80), which the app's systems
    /// outside core's frame do not ask (`ui::party::hold`).
    pub picker: bool,
}

/// Whether the world's clock stands this frame: the game is paused (`CClientExoApp::SetPaused` 0x005D6740, which stops
/// the world timer through `SetWorldClocksStopped` 0x005D5540), or the app holds it ([`ClockHolds`]). A cutscene's
/// hold, which also stops the exe's clocks (`GameModeCutscene` 0x00692B17), is the world's `held`: the clock goes on
/// under it so the cut's figures move, and the world's time stands by itself (core's `World::advance_clock`).
pub fn clock_stands(game_paused: bool, holds: ClockHolds) -> bool {
    game_paused || holds.picker
}

/// The longest frame the world timer steps: the float at 0x00AE7BD8 (0.1 s) that `EC::WorldTimer::Update` (0x00A358F0)
/// takes in the frame's place when the frame is not below the double at 0x00AE7D70 (0.1).
pub const WORLD_FRAME_MAX_SECONDS: f64 = 0.1;

/// [`WORLD_FRAME_MAX_SECONDS`] as the clock's duration.
pub fn world_frame_max() -> std::time::Duration {
    std::time::Duration::from_secs_f64(WORLD_FRAME_MAX_SECONDS)
}

/// `FrameStep`'s update of the frame clock at `now` (0x004025C0, `ITimer::Update` 0x004CB160): the step becomes the
/// time since the last update, or for the first since the clock was made, uncapped, which is what the clock's `delta`
/// answers until the next. Left: the exe's step kept from the update before where the machine's clock reads behind the
/// stamp (`if (now >= microseconds)`): an `Instant` never goes back, so the step there is 0.
pub fn step_frame_clock(clock: &mut Time<Frame>, now: std::time::Instant) {
    let last = clock.context().last;
    clock.advance_by(now.saturating_duration_since(last));
    clock.context_mut().last = now;
}

/// The world timer's speed (+0x54), which `EC::WorldTimer::Update` (0x00A358F0) multiplies the frame by after capping
/// it (0x00A3593E the cap, 0x00A35963 the product): a long frame steps [`world_frame_max()`] times the speed. Bevy
/// scales the frame first and caps the product, so the clock's cap is kept at the speed's share of
/// [`world_frame_max()`], which gives the same step. At speed 0 every step is 0 and the cap, which Bevy refuses at
/// zero, is left as it was.
pub fn set_world_speed(time: &mut Time<Virtual>, speed: f32) {
    time.set_relative_speed(speed);
    let cap = world_frame_max().mul_f64(f64::from(speed));
    if !cap.is_zero() {
        time.set_max_delta(cap);
    }
}

/// The animation manager's update (`AnimationManager::Update` 0x0080E280, called by `FrameStep` 0x004025C0 once the
/// frame clock is updated): `frame`, the step that update made, capped and scaled by the fade's value `FrameUpdate` has
/// just set (`SetTimeScale`, slot 0x18), whatever its sign; the game step is 0 while the manager's byte is set
/// (`paused`, which the world clocks' changes set, `World::set_world_clocks_stopped` 0x005D5540, and character creation
/// clears with the clock stopped), the pause-independent step runs on. Answers the game step; the clock steps by it,
/// none below 0.
pub fn step_animation_clock(clock: &mut Time<Animation>, frame: f32, scale: f32, paused: bool) -> f32 {
    use paragon_core::app::time_scale::animation_step;
    let pause_independent = animation_step(frame, scale, false);
    clock.context_mut().pause_independent = pause_independent;
    let game = if paused { 0.0 } else { pause_independent };
    clock.advance_by(std::time::Duration::from_secs_f32(game.max(0.0)));
    game
}
