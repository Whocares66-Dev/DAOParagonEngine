//! The order of one frame's effects in `Update`, as the exe's frame loop has it (`EclipseGame::Update` 0x00412EB0, read in
//! the audits order-animation-frame.md, order-camera-frame.md and order-render-frame.md), as public system sets that the
//! rest of the app orders against, and the animation clock's own step.
//!
//! The frame, vanilla (F1 to F5) and the sets that stand for it:
//! 1. F1 `DispatchInput` (0x00412EB0): the input's messages are handled before the world. [`InputDispatchSet`] is where a
//!    system that turns input into orders for the world goes (nothing sits in it yet: the click has to follow the HUD's pick,
//!    which follows the interface's update, F5; see [`ModeUpdateSet`]).
//! 2. F3 `CClientExoApp::FrameUpdate` (0x005D7560) -> `GameModeController::Update` (0x00641F90), the world's frame, in
//!    [`WorldPassSet`]: core's walk of it (`paragon_core::frame`, its order declared once), run by
//!    `scripting::world_pass::world_frame`, whose host parts are schedules of their own. The client pass's
//!    (`scripting::world_pass::ClientPass`):
//!    - V3b each creature's clip events first: `CCObject::DispatchAnimationEvents` (0x0069A600), the first thing of
//!      `RefreshIsInParty` (0x006BD4D0), before its own movement and every creature's AI of the frame, throttled or not. The
//!      readers of the clips' events are in [`ClipEventSet`], first in the client pass.
//!    - V3c the movement controller, root motion (`ApplyRootMotion` 0x006A3150, in `UpdateMovement` 0x006BB890), body tilt
//!      (0x006A7AE0); the commands are the creatures' updates after the drain.
//! 3. After the world pass, the mode's update (`GameModeExplore::Update` 0x00712F90: the cursor's pick, `UpdatePlayerSteering`,
//!    whose orders are first stepped next frame) and `GameMode::Update` (0x00694640: `UpdateCamera`, the rig and its shake, then
//!    `LodManager::Update` 0x00619060): [`ModeUpdateSet`].
//! 4. FrameUpdate's tail: the fade's scale given to the world timer and to the animation manager (`SetTimeScale`, slot 0x18),
//!    F4 `FrameStep` (0x004025C0) stepping the animation clock with it the same frame, F5 `UpdateGUI` before the scenes' tick:
//!    the interface's update is after the mode's ([`InterfaceUpdateSet`]).
//!
//! Every system of `Update` that writes the script world has its place in this order: before the world pass
//! ([`InputDispatchSet`]), in it, or after it (`.after(WorldPassSet)` for what the app does with what the pass asked,
//! [`ModeUpdateSet`], [`InterfaceUpdateSet`]). [`unordered_world_writers`] lists the pairs that have none
//! (`PARAGON_ORDER_CHECK` logs them at start).
//!
//! The animation clock: `AnimationManager::Update` (0x0080E280) steps by `min(now - last, 0.1) x scale`, the scale being what
//! `FrameUpdate` has just set from the fade, so a change of the scale is seen by the clips in the frame it is made; the world
//! timer's `Update` (0x00A358F0) caps its frame at the same 0.1 s but multiplies by the speed stored a frame before. Bevy's
//! `Time` is the world's (`Time<Virtual>`, capped at 100 ms in main.rs, and `set_relative_speed` taking effect at the next
//! frame's `First`, as the timer's speed does); [`AnimationStep`] is the animation's, which `animation_time_in` gives the clip
//! systems as their `Time`.
//!
//! Not pipelined away: the exe's render is pipelined with the simulation as Bevy's is, so `PipelinedRenderingPlugin` stays on.
//! `TickScene` (0x0052A090) waits for the render thread (`WaitForRenderThread` 0x00527840, `RenderCommandProcessorTask::
//! DrainAndReset`) only once a frame, after the scene's animation, face and object updates, before the emitters (the
//! `frameFirst` branch, 0x0052A116), and the frame's draw commands go to a command ring that `ThreadedGraphicsDriver` fills
//! (0x00A228C0 `Present`, 0x00A233A0 `PresentSurface`: a wait only when the ring is full). So frame N's render runs while frame
//! N+1's input, world pass and camera are computed: the picture shown is one frame behind the input read, in the exe as here.

use bevy::prelude::*;

/// The input's messages turned into orders (F1, `DispatchInput` 0x00412EB0), before the world pass.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InputDispatchSet;

/// The readers of a clip's events (the `OnAnimationEvent` handlers of `CCObject::DispatchAnimationEvents` 0x0069A600, V3b):
/// the movement controller's events 25 and 26, a node hidden or shown (0x27 and 0x28), a visual effect played once (0x26) and
/// the game speed (0x21). They run first in the client pass (`scripting::world_pass::ClientPass`), the events of the last
/// frame's animation tick being delivered before any creature's controller or AI of this frame, and the game speed before
/// the time scale is taken (`game_time_scale`, after the mode's update).
/// The events are written in `PostUpdate` (Bevy's `advance_animations`), so each is read one frame on, as the exe's are
/// (produced by the animation tick F5a, delivered at F3 of the next frame).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClipEventSet;

/// The world's frame (`GameModeController::Update` 0x00641F90, V3 to V8: the switch, the client pass with the movement
/// controller, the root motion and the body tilt, the drain, the creatures' commands and AI), then what the app does with
/// what it asked.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct WorldPassSet;

/// The mode's update after the world pass (`GameModeExplore::Update` 0x00712F90 and `GameMode::Update` 0x00694640): the
/// camera's controller and its shake, the player's steering, and `LodManager::Update` (0x00619060) after the camera.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModeUpdateSet;

/// The interface's update (F5, `UpdateGUI` 0x0052A470 in `UpdateFrame`, after `FrameUpdate` and `FrameStep`): the movies
/// advanced, what they send handled as they send it, the screens' views made of the world the frame left. After the mode's
/// update.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InterfaceUpdateSet;

/// The animation clock's step this frame, seconds (`AnimationManager::Update` 0x0080E280): set by the time scale's system
/// ([`step_time_scale_between`]), read by the clip systems through `Time` between [`animation_time_in`] and [`animation_time_out`].
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct AnimationStep(pub f32);

/// The world's `Time` while the clip systems have the animation's.
#[derive(Resource, Default)]
struct WorldTime(Option<Time>);

pub struct FrameOrderPlugin;

impl Plugin for FrameOrderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AnimationStep>()
            .init_resource::<WorldTime>()
            .configure_sets(
                Update,
                (InputDispatchSet, WorldPassSet, ModeUpdateSet, InterfaceUpdateSet).chain(),
            )
            .add_systems(Startup, log_unordered_world_writers.run_if(order_check_asked))
            // The clip events' readers come first in the client pass, before its gate and its walk.
            .configure_sets(
                crate::scripting::world_pass::ClientPass,
                ClipEventSet.before(crate::creature::update_gate::UpdateGateSet),
            )
            .add_systems(
                PostUpdate,
                (
                    animation_time_in.before(crate::creature::clipset::advance),
                    animation_time_out
                        .after(crate::creature::clipset::expire)
                        .after(animation_time_in),
                ),
            );
    }
}

/// The pairs of systems of a schedule that both use the script world, one at least writing it, with no order between
/// them, by name: the frame of the exe is one chain of calls (`EclipseGame::Update` 0x00412EB0), so two such always have
/// an order there, and a pair without one here runs in whichever order the schedule's build happens to give.
pub fn unordered_world_writers(
    world: &mut World,
    label: impl bevy::ecs::schedule::ScheduleLabel,
) -> Vec<(String, String)> {
    world.schedule_scope(label, |world, schedule| {
        if let Err(error) = schedule.initialize(world) {
            panic!("the schedule does not build: {error}");
        }
        let Some(script_world) = world.component_id::<crate::scripting::ScriptWorld>() else {
            return Vec::new();
        };
        let names: bevy::platform::collections::HashMap<_, String> = schedule
            .systems()
            .map(|systems| systems.map(|(key, system)| (key, system.name().to_string())).collect())
            .unwrap_or_default();
        schedule
            .graph()
            .conflicting_systems()
            .0
            .iter()
            .filter(|(_, _, on)| on.contains(&script_world))
            .map(|(a, b, _)| {
                (
                    names.get(a).cloned().unwrap_or_default(),
                    names.get(b).cloned().unwrap_or_default(),
                )
            })
            .collect()
    })
}

/// Whether `PARAGON_ORDER_CHECK` asks for [`log_unordered_world_writers`].
fn order_check_asked() -> bool {
    std::env::var_os("PARAGON_ORDER_CHECK").is_some()
}

/// `Update`'s pairs of [`unordered_world_writers`], logged once every plugin has added its systems.
fn log_unordered_world_writers(world: &mut World) {
    let pairs = unordered_world_writers(world, Update);
    for (a, b) in &pairs {
        warn!("no order between two writers of the script world: {a} and {b}");
    }
    info!(
        "{} unordered pairs of writers of the script world in Update",
        pairs.len()
    );
}

/// Holds of the world's clock that are not the game's pause: the app's own, for what the exe gates otherwise.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct ClockHolds {
    /// The party picker is up: its mode has no world pass (slot 18, the false stub 0x005C5E80), which the app's systems
    /// outside core's frame do not ask (`ui::party::hold`).
    pub picker: bool,
}

/// Whether the world's clock stands this frame: the game is paused (`CClientExoApp::SetPaused` 0x005D6740, which stops the
/// world timer through `SetWorldClocksStopped` 0x005D5540), or the app holds it ([`ClockHolds`]). A cutscene's hold, which
/// also stops the exe's clocks (`GameModeCutscene` 0x00692B17), is the world's `held`: the clock goes on under it so the
/// cut's figures move, and the world's time stands by itself (core's `World::advance_clock`).
pub fn clock_stands(game_paused: bool, holds: ClockHolds) -> bool {
    game_paused || holds.picker
}

/// The world's clock follows the game's pause at the head of the frame, before Bevy steps it (`First`, before
/// `TimeSystems`): the exe stops and starts its world timer only through `SetWorldClocksStopped` (0x005D5540) and skips its
/// `Advance` at the next frame's head while stopped (0x005D757E), so a pause asked anywhere in a frame stops the next
/// frame's step and none of this one's. Every reader in the frame asks the world (`World::paused`), not the clock.
pub fn follow_pause(
    world: Option<Res<crate::scripting::ScriptWorld>>,
    holds: Res<ClockHolds>,
    mut clock: ResMut<Time<Virtual>>,
) {
    let paused = world.as_ref().is_some_and(|w| w.0.paused());
    let stands = clock_stands(paused, *holds);
    if stands != clock.is_paused() {
        if stands {
            clock.pause();
        } else {
            clock.unpause();
        }
    }
}

/// The longest frame the world timer steps: the float at 0x00AE7BD8 (0.1 s) that `EC::WorldTimer::Update` (0x00A358F0)
/// takes in the frame's place when the frame is not below the double at 0x00AE7D70 (0.1).
pub const WORLD_FRAME_MAX_SECONDS: f64 = 0.1;

/// [`WORLD_FRAME_MAX_SECONDS`] as the clock's duration.
pub fn world_frame_max() -> std::time::Duration {
    std::time::Duration::from_secs_f64(WORLD_FRAME_MAX_SECONDS)
}

/// The world's clock as the app starts it (`EC::WorldTimer::Update` 0x00A358F0): at speed 1, a frame of at most
/// [`world_frame_max()`], so below 10 fps the world runs slow rather than leaping. Bevy's own cap is 0.25 s; `TimePlugin`
/// keeps a `Time<Virtual>` already there.
pub fn world_clock() -> Time<Virtual> {
    Time::<Virtual>::from_max_delta(world_frame_max())
}

/// The seconds the game mode's update is given (`CClientExoApp::FrameUpdate` 0x005D7560 passes `GameModeController::Update`
/// the frame clock's step, `EclipseGame` +0xB4 slot 8 at 0x005D759B, to the call at 0x005D75BA; `FrameStep` 0x004025C0 steps
/// that clock each frame). The game's pause stops only the world timer (`WorldTimer::Advance` 0x00A35A10 is jumped over at
/// 0x005D757E while `pausedFlag` is set),
/// so the mode's countdowns run while paused: the cursor's pick (+0x6E4) and the post-cutscene filter in
/// `GameModeExplore::Update` (0x00712F90). Paragon's world clock is `Time<Virtual>`, paused with the game, so these take
/// Bevy's real clock: on the world's, a pause froze the pick, and a paused training step's move click found no ground (#519).
///
/// The step it is given is the one the frame clock's last update left: `FrameUpdate` reads the clock (0x005D7590-0x005D759B)
/// before `FrameStep` updates it later in the same frame (the call at 0x00412FD4, after `FrameUpdate`'s at 0x00412FAD), so
/// the mode, the camera, the roof fade, the sound update and the time scale's fade take the time between the last two
/// `FrameStep`s, and only the animation manager, which `FrameStep` steps after the update, takes the new one
/// ([`FrameClock`]). Where the app keeps no frame clock (a test's schedule), the step is Bevy's real one for the frame.
#[derive(bevy::ecs::system::SystemParam)]
pub struct ModeClock<'w> {
    real: Res<'w, Time<Real>>,
    frame: Option<Res<'w, FrameClock>>,
}

impl ModeClock<'_> {
    /// The seconds the mode's update is given this frame.
    pub fn delta_secs(&self) -> f32 {
        self.frame
            .as_ref()
            .and_then(|clock| clock.delta_secs())
            .unwrap_or_else(|| self.real.delta_secs())
    }
}

/// The frame clock (`EclipseGame` +0xB4, an `ITimer`): `FrameStep` (0x004025C0) updates it once a frame, after
/// `CClientExoApp::FrameUpdate` and before the animation manager's update, by the real time since its last update
/// (`ITimer::Update` 0x004CB160, from `Clock::Microseconds`, with no cap). Its step therefore spans the last frame's
/// drawing and this frame's update, and what reads it before `FrameStep` reads the step the frame before left.
#[derive(Resource, Debug, Default)]
pub struct FrameClock {
    /// When `FrameStep` last updated the clock.
    last: Option<std::time::Instant>,
    /// The step that update made, seconds: none until the clock has been updated twice.
    step: Option<f32>,
}

impl FrameClock {
    /// `FrameStep`'s update of the clock at `now` (0x004025C0): the step becomes the time since the last update, which is
    /// what the answer and [`FrameClock::delta_secs`] give until the next.
    pub fn step_at(&mut self, now: std::time::Instant) -> Option<f32> {
        if let Some(last) = self.last {
            self.step = Some(now.saturating_duration_since(last).as_secs_f32());
        }
        self.last = Some(now);
        self.step
    }

    /// The clock's step as its last update left it (slot 8, the read at 0x005D759B), seconds.
    pub fn delta_secs(&self) -> Option<f32> {
        self.step
    }
}

/// The world timer's speed (+0x54), which `EC::WorldTimer::Update` (0x00A358F0) multiplies the frame by after capping it
/// (0x00A3593E the cap, 0x00A35963 the product): a long frame steps [`world_frame_max()`] times the speed. Bevy scales the
/// frame first and caps the product, so the clock's cap is kept at the speed's share of [`world_frame_max()`], which gives the
/// same step. At speed 0 every step is 0 and the cap, which Bevy refuses at zero, is left as it was.
pub fn set_world_speed(time: &mut Time<Virtual>, speed: f32) {
    time.set_relative_speed(speed);
    let cap = world_frame_max().mul_f64(f64::from(speed));
    if !cap.is_zero() {
        time.set_max_delta(cap);
    }
}

/// The game's time scale for the frame (`CClientExoApp::FrameUpdate` 0x005D7560, after the mode's update): the fade advances by
/// the frame clock's seconds, none while the world timer's step is 0 (`stopped`: the world clocks stopped, the timer frozen with a
/// delta of 0, by the game's pause or a cutscene's hold); a value of 0 or more is the world timer's speed (+0x54, which its
/// next `Advance` takes: Bevy's relative speed, applied at the next `First`), and the animation manager's scale, which
/// `FrameStep` steps the clips with in this same frame: the returned [`AnimationStep`]. The clips stop by the animation
/// manager's own byte, which the world clocks' changes set (`World::set_world_clocks_stopped`, 0x005D5540, reached from the
/// game's pause and a cutscene's hold) and character creation clears with the clock stopped.
///
/// The frame clock's two steps are apart: the fade advances by `before`, the step `FrameUpdate` read before `FrameStep`
/// updated the clock (0x005D759B), and the clips are stepped by `real`, the step that update made
/// (`AnimationManager::Update` 0x0080E280, called by `FrameStep` 0x004025C0 once the clock is updated).
pub fn step_time_scale_between(
    scale: &mut paragon_core::app::time_scale::TimeScale,
    animations: &paragon_core::app::time_scale::AnimationPause,
    stopped: bool,
    time: &mut Time<Virtual>,
    before: f32,
    real: f32,
) -> f32 {
    scale.advance(if stopped { 0.0 } else { before });
    let current = scale.current();
    if current >= 0.0 && time.relative_speed() != current {
        set_world_speed(time, current);
    }
    paragon_core::app::time_scale::animation_step(real, current, animations.paused())
}

/// The clip systems' `Time` is the animation clock's for the frame: the step `FrameStep` gives `AnimationManager::Update`
/// (0x0080E280). The world's is kept to be put back by [`animation_time_out`].
fn animation_time_in(step: Res<AnimationStep>, mut time: ResMut<Time>, mut kept: ResMut<WorldTime>) {
    let mut clip = *time;
    clip.advance_by(std::time::Duration::from_secs_f32(step.0.max(0.0)));
    kept.0 = Some(std::mem::replace(&mut *time, clip));
}

/// The world's `Time` put back after the clips are stepped.
fn animation_time_out(mut time: ResMut<Time>, mut kept: ResMut<WorldTime>) {
    if let Some(world) = kept.0.take() {
        *time = world;
    }
}

#[cfg(test)]
mod order_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::app::time_scale::{AnimationPause, TimeScale};
    use std::time::Duration;

    #[derive(Resource, Default)]
    struct Log(Vec<&'static str>);

    /// [`step_time_scale_between`] on a frame clock whose step before and after its update is the one `real`.
    fn step_time_scale(
        scale: &mut TimeScale,
        animations: &AnimationPause,
        stopped: bool,
        time: &mut Time<Virtual>,
        real: f32,
    ) -> f32 {
        step_time_scale_between(scale, animations, stopped, time, real, real)
    }

    fn log(what: &'static str) -> impl Fn(ResMut<Log>) {
        move |mut l| l.0.push(what)
    }

    /// The order of a frame's effects (0x00412EB0, 0x005D7560, 0x00712F90, 0x00694640): input, the world's frame, the mode's
    /// update; whatever order the systems were added in.
    #[test]
    fn the_frames_sets_run_in_the_exes_order() {
        let mut app = App::new();
        app.init_resource::<Log>()
            .insert_resource(Time::<()>::default())
            .add_plugins(FrameOrderPlugin);
        app.add_systems(Update, log("mode").in_set(ModeUpdateSet))
            .add_systems(Update, log("world").in_set(WorldPassSet))
            .add_systems(Update, log("input").in_set(InputDispatchSet));
        app.update();
        assert_eq!(app.world().resource::<Log>().0, ["input", "world", "mode"]);
    }

    /// `FrameUpdate` (0x005D7560) skips only the world timer's `Advance` while paused (0x005D757E) and gives the mode's update
    /// the frame clock's step (0x005D759B): with the world's clock paused, the mode's clock still runs, so the explore mode's
    /// pick goes on under a paused training step (#519).
    #[test]
    fn the_modes_clock_runs_while_the_world_is_paused() {
        #[derive(Resource, Default)]
        struct Seen(f32, f32);
        let mut app = App::new();
        app.init_resource::<Seen>()
            .insert_resource(Time::<Real>::new(std::time::Instant::now()))
            .insert_resource(world_clock())
            .add_systems(
                Update,
                |mode: ModeClock, world: Res<Time<Virtual>>, mut seen: ResMut<Seen>| {
                    seen.0 += mode.delta_secs();
                    seen.1 += world.delta_secs();
                },
            );
        let start = std::time::Instant::now();
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        for frame in 1..=3u32 {
            let at = start + Duration::from_millis(u64::from(frame) * 50);
            app.world_mut().resource_mut::<Time<Real>>().update_with_instant(at);
            app.update();
        }
        let seen = app.world().resource::<Seen>();
        assert!(seen.0 > 0.0, "the mode's clock stood still under the pause");
        assert_eq!(seen.1, 0.0, "the world's clock moved under the pause");
    }

    /// When the game is paused by any path, the world's clock shall step nothing from the next frame's head until the game
    /// is unpaused; the party picker's hold shall stand the clock with the game left unpaused.
    /// [`SetWorldClocksStopped` 0x005D5540; FrameUpdate's `Advance` skipped while stopped, 0x005D757E; slot 18 0x005C5E80]
    #[test]
    fn the_worlds_clock_follows_the_games_pause_at_the_frames_head() {
        let mut app = App::new();
        app.add_plugins(bevy::time::TimePlugin)
            .init_resource::<crate::scripting::ScriptWorld>()
            .init_resource::<ClockHolds>()
            .add_systems(First, follow_pause.before(bevy::time::TimeSystems));
        let stands = |app: &App| {
            let clock = app.world().resource::<Time<Virtual>>();
            (clock.is_paused(), clock.delta().is_zero())
        };
        app.update();
        assert!(!stands(&app).0, "running");
        app.world_mut()
            .resource_mut::<crate::scripting::ScriptWorld>()
            .0
            .set_paused(true);
        app.update();
        assert_eq!(stands(&app), (true, true), "paused: the frame steps nothing");
        app.world_mut()
            .resource_mut::<crate::scripting::ScriptWorld>()
            .0
            .set_paused(false);
        app.update();
        assert!(!stands(&app).0, "unpaused");
        app.world_mut().resource_mut::<ClockHolds>().picker = true;
        app.update();
        assert_eq!(stands(&app), (true, true), "the picker holds the clock");
        assert!(
            !app.world().resource::<crate::scripting::ScriptWorld>().0.paused(),
            "and pauses no game"
        );
    }

    /// While a frame's update runs, the frame clock shall answer the step its last update left, and after `FrameStep` has
    /// updated it, the time since that update; before a second update it has no step to give. [CClientExoApp::FrameUpdate
    /// 0x005D7560: the read at 0x005D759B; EclipseGame::Update 0x00412EB0: FrameUpdate at 0x00412FAD, FrameStep at
    /// 0x00412FD4; ITimer::Update 0x004CB160]
    #[test]
    fn the_frame_clock_answers_its_last_step_until_frame_step_updates_it() {
        let start = std::time::Instant::now();
        let mut clock = FrameClock::default();
        assert_eq!(clock.delta_secs(), None);
        assert_eq!(clock.step_at(start), None);
        // The second frame: its update reads nothing yet, its FrameStep makes the first step.
        assert_eq!(clock.delta_secs(), None);
        assert_eq!(clock.step_at(start + Duration::from_millis(20)), Some(0.02));
        // The third frame stalls for half a second: its update still reads the 20 ms, and the stall is the next frame's.
        assert_eq!(clock.delta_secs(), Some(0.02));
        assert_eq!(clock.step_at(start + Duration::from_millis(520)), Some(0.5));
        assert_eq!(clock.delta_secs(), Some(0.5));
    }

    /// `FrameUpdate` (0x005D7560) gives the animation manager the scale of the frame, which `FrameStep` (0x004025C0) steps by
    /// the same frame (0x0080E280), where the world timer takes the speed at its next `Advance` (0x00A358F0).
    #[test]
    fn a_scale_set_this_frame_steps_the_animation_this_frame_and_the_world_the_next() {
        let mut scale = TimeScale::default();
        scale.acquire(7);
        scale.animation_event("0.5", 7);
        let mut time = Time::<Virtual>::default();
        assert_eq!(time.relative_speed(), 1.0);
        let step = step_time_scale(
            &mut scale,
            &AnimationPause::default(),
            time.is_paused(),
            &mut time,
            0.016,
        );
        // The fade has begun to move (0x005CC4D0), so the scale is below 1 already: the clips take it now.
        assert!(scale.current() < 1.0);
        assert!((step - 0.016 * scale.current()).abs() < 1e-7, "{step}");
        // The world's own speed is set for its next frame's advance: Bevy takes it at the next `First`.
        assert_eq!(time.relative_speed(), scale.current());
        // Paused: no step for the animation (0x0080E280, +0x74).
        time.pause();
        let mut stopped = AnimationPause::default();
        stopped.clocks_stopped(true);
        assert_eq!(
            step_time_scale(&mut scale, &stopped, time.is_paused(), &mut time, 0.016),
            0.0
        );
    }

    /// Character creation's enter (0x00719540) pauses the game and then unpauses the animation manager (0x0071966D): the clips
    /// step while the world clock stands, until the clocks next change (`SetWorldClocksStopped` 0x005D5540 hands only a change
    /// on), and the fade, which is the world timer's, stays.
    #[test]
    fn creations_unpause_steps_the_clips_under_a_paused_clock() {
        let mut scale = TimeScale::default();
        scale.set_time_scale(0.5, 1.0, None);
        let mut animations = AnimationPause::default();
        let mut time = Time::<Virtual>::default();
        time.pause();
        animations.clocks_stopped(true);
        animations.set_paused(false);
        assert!((step_time_scale(&mut scale, &animations, time.is_paused(), &mut time, 0.016) - 0.016).abs() < 1e-7);
        assert!((scale.current() - 1.0).abs() < 1e-6, "the paused world holds the fade");
        // Without creation's unpause the same pause stops them.
        let mut animations = AnimationPause::default();
        animations.clocks_stopped(true);
        assert_eq!(
            step_time_scale(&mut scale, &animations, time.is_paused(), &mut time, 0.016),
            0.0
        );
    }

    /// `FrameUpdate` (0x005D77B3) advances the fade by the frame's seconds, once: a ramp of 1 s from 1 to 0.5 is half way
    /// along the sine ease (0x005CC4D0) after 0.5 s, at 0.75, and at its end after another.
    #[test]
    fn the_fade_advances_by_the_frames_seconds() {
        let mut scale = TimeScale::default();
        scale.set_time_scale(0.5, 1.0, None);
        let mut time = Time::<Virtual>::default();
        step_time_scale(&mut scale, &AnimationPause::default(), time.is_paused(), &mut time, 0.5);
        assert!((scale.current() - 0.75).abs() < 1e-6, "{}", scale.current());
        step_time_scale(&mut scale, &AnimationPause::default(), time.is_paused(), &mut time, 0.5);
        assert!((scale.current() - 0.5).abs() < 1e-6, "{}", scale.current());
    }

    /// `FrameUpdate` (0x005D778E to 0x005D77A1): where the world timer's step of the frame is 0, the paused game, the fade is
    /// advanced by 0 and a ramp under way stays where it is; it goes on when the game does.
    #[test]
    fn a_paused_game_holds_the_fade() {
        let mut scale = TimeScale::default();
        scale.set_time_scale(0.5, 1.0, None);
        let mut time = Time::<Virtual>::default();
        time.pause();
        step_time_scale(&mut scale, &AnimationPause::default(), time.is_paused(), &mut time, 0.5);
        step_time_scale(&mut scale, &AnimationPause::default(), time.is_paused(), &mut time, 0.5);
        assert!((scale.current() - 1.0).abs() < 1e-6, "{}", scale.current());
        time.unpause();
        step_time_scale(&mut scale, &AnimationPause::default(), time.is_paused(), &mut time, 0.5);
        assert!((scale.current() - 0.75).abs() < 1e-6, "{}", scale.current());
    }

    /// `FrameUpdate` (0x005D77C8 to 0x005D77D9): a fade value of 0 or more is stored as the world timer's speed (+0x54), 0
    /// itself included (`TEST AH, 0x1`: only a value under 0 jumps the store).
    #[test]
    fn a_scale_of_zero_or_more_is_the_worlds_speed() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        scale.set_time_scale(0.25, 0.0, None);
        step_time_scale(
            &mut scale,
            &AnimationPause::default(),
            time.is_paused(),
            &mut time,
            0.016,
        );
        assert_eq!(time.relative_speed(), 0.25);
        scale.set_time_scale(0.0, 0.0, None);
        step_time_scale(
            &mut scale,
            &AnimationPause::default(),
            time.is_paused(),
            &mut time,
            0.016,
        );
        assert_eq!(time.relative_speed(), 0.0);
    }

    /// `FrameUpdate` (0x005D77D1): a fade value under 0 jumps over the store, so the world timer keeps the speed it had.
    #[test]
    fn a_scale_under_zero_leaves_the_worlds_speed() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        scale.set_time_scale(0.25, 0.0, None);
        step_time_scale(
            &mut scale,
            &AnimationPause::default(),
            time.is_paused(),
            &mut time,
            0.016,
        );
        scale.set_time_scale(-0.5, 0.0, None);
        step_time_scale(
            &mut scale,
            &AnimationPause::default(),
            time.is_paused(),
            &mut time,
            0.016,
        );
        assert_eq!(time.relative_speed(), 0.25);
    }

    /// `FrameUpdate` (0x005D77E0 to 0x005D77F6) hands the animation manager the fade's value after the sign test's two ways
    /// have joined: the clips' step of the frame is scaled by it whether it went to the world timer or not.
    #[test]
    fn the_animation_takes_the_scale_whatever_its_sign() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        let animations = AnimationPause::default();
        scale.set_time_scale(0.25, 0.0, None);
        assert!(
            (step_time_scale(&mut scale, &animations, time.is_paused(), &mut time, 0.016) - 0.016 * 0.25).abs() < 1e-7
        );
        scale.set_time_scale(-0.5, 0.0, None);
        assert!(
            (step_time_scale(&mut scale, &animations, time.is_paused(), &mut time, 0.016) - 0.016 * -0.5).abs() < 1e-7
        );
    }

    /// The world's clock as the app starts it and the machine's, which has been read once.
    fn clocks() -> (Time<Virtual>, Time<Real>) {
        let mut real = Time::<Real>::default();
        real.update_with_duration(Duration::ZERO);
        (world_clock(), real)
    }

    /// A frame `micros` after the last: the machine's clock read and the world's stepped, as Bevy's `First` does. Answers
    /// the world's step.
    fn frame(world: &mut Time<Virtual>, real: &mut Time<Real>, micros: u64) -> Duration {
        real.update_with_duration(Duration::from_micros(micros));
        bevy::time::update_virtual_time(&mut Time::default(), world, real);
        world.delta()
    }

    /// 0x00A358F6: a frozen timer answers 0 and its total stands, paused (the virtual clock) or held (the world's `now`).
    #[test]
    fn a_frozen_world_timer_steps_nothing_and_its_total_stands() {
        let (mut clock, mut real) = clocks();
        frame(&mut clock, &mut real, 16_000);
        clock.pause();
        assert_eq!(frame(&mut clock, &mut real, 16_000), Duration::ZERO);
        assert_eq!(frame(&mut clock, &mut real, 700_000), Duration::ZERO);
        assert_eq!(clock.elapsed(), Duration::from_micros(16_000));

        // Held (a cutscene): the clock goes on and the world's time does not.
        let (mut clock, mut real) = clocks();
        let mut world = paragon_core::world::World::default();
        frame(&mut clock, &mut real, 16_000);
        world.tick(clock.elapsed_secs_f64());
        let stood = world.now;
        world.set_held(true);
        frame(&mut clock, &mut real, 16_000);
        world.tick(clock.elapsed_secs_f64());
        assert_eq!(world.now, stood);
    }

    /// 0x00A35931, 0x00A3595A: the frame is the clock's time since the last update's reading, each update's reading being
    /// where the next is measured from.
    #[test]
    fn the_world_timer_steps_the_time_since_its_last_reading() {
        let (mut clock, mut real) = clocks();
        assert_eq!(frame(&mut clock, &mut real, 16_000), Duration::from_micros(16_000));
        assert_eq!(frame(&mut clock, &mut real, 33_333), Duration::from_micros(33_333));
        assert_eq!(frame(&mut clock, &mut real, 1), Duration::from_micros(1));
        assert_eq!(frame(&mut clock, &mut real, 0), Duration::ZERO);
    }

    /// 0x00A3593E to 0x00A35950: a frame of 0.1 s (0x00AE7BD8) or more steps as 0.1 s; one below it is kept whole.
    #[test]
    fn a_long_frame_steps_the_world_by_the_cap() {
        let (mut clock, mut real) = clocks();
        assert_eq!(frame(&mut clock, &mut real, 500_000), world_frame_max());
        assert_eq!(frame(&mut clock, &mut real, 60_000_000), world_frame_max());
        assert_eq!(frame(&mut clock, &mut real, 100_000), world_frame_max());
        assert_eq!(frame(&mut clock, &mut real, 99_999), Duration::from_micros(99_999));
    }

    /// 0x00A3595D to 0x00A35963: the step is the capped frame times the speed (+0x54), the cap taken before the product:
    /// a 150 ms frame at half speed steps 50 ms, not 75, and an 80 ms frame at double speed steps 160 ms, not 100.
    #[test]
    fn the_world_steps_the_capped_frame_times_the_speed() {
        let (mut clock, mut real) = clocks();
        set_world_speed(&mut clock, 0.5);
        assert_eq!(frame(&mut clock, &mut real, 20_000), Duration::from_millis(10));
        assert_eq!(frame(&mut clock, &mut real, 150_000), world_frame_max() / 2);
        assert_eq!(frame(&mut clock, &mut real, 2_000_000), world_frame_max() / 2);
        set_world_speed(&mut clock, 2.0);
        assert_eq!(frame(&mut clock, &mut real, 80_000), Duration::from_millis(160));
        assert_eq!(frame(&mut clock, &mut real, 150_000), world_frame_max() * 2);
        // Speed 0 steps nothing, and the speed after it caps as its own.
        set_world_speed(&mut clock, 0.0);
        assert_eq!(frame(&mut clock, &mut real, 150_000), Duration::ZERO);
        set_world_speed(&mut clock, 1.0);
        assert_eq!(frame(&mut clock, &mut real, 150_000), world_frame_max());
    }

    /// 0x00A3595D: the speed is the one stored before the update (`FrameUpdate` 0x005D7560 stores it after the frame's
    /// `Advance`), so a speed set in a frame leaves that frame's step and scales the next, a long one from the cap.
    #[test]
    fn a_speed_set_in_a_frame_scales_the_world_from_the_next() {
        let (mut clock, mut real) = clocks();
        let mut scale = TimeScale::default();
        scale.acquire(7);
        scale.animation_event("0.5", 7);
        assert_eq!(frame(&mut clock, &mut real, 16_000), Duration::from_micros(16_000));
        step_time_scale(
            &mut scale,
            &AnimationPause::default(),
            clock.is_paused(),
            &mut clock,
            0.016,
        );
        let speed = f64::from(scale.current());
        assert!(speed < 1.0);
        assert_eq!(
            clock.delta(),
            Duration::from_micros(16_000),
            "the frame stepped already"
        );
        assert_eq!(
            frame(&mut clock, &mut real, 16_000),
            Duration::from_micros(16_000).mul_f64(speed)
        );
        step_time_scale(
            &mut scale,
            &AnimationPause::default(),
            clock.is_paused(),
            &mut clock,
            0.0,
        );
        assert_eq!(frame(&mut clock, &mut real, 400_000), world_frame_max().mul_f64(speed));
    }

    /// 0x00A35972: each step is added to the timer's total, which the world's time is read from (`World::tick`).
    #[test]
    fn the_worlds_steps_add_up_to_its_total() {
        let (mut clock, mut real) = clocks();
        let mut world = paragon_core::world::World::default();
        let mut total = Duration::ZERO;
        for micros in [16_000, 250_000, 8_000] {
            total += frame(&mut clock, &mut real, micros);
            assert_eq!(clock.elapsed(), total);
            world.tick(clock.elapsed_secs_f64());
            assert_eq!(world.now, total.as_secs_f64());
        }
        assert_eq!(
            total,
            Duration::from_micros(16_000) + world_frame_max() + Duration::from_micros(8_000)
        );
    }

    /// The animation's cap is 0.1 s (0xAE7D70) and the world's is too (0xAE7BD8): a long frame steps both by 0.1 s.
    #[test]
    fn a_long_frame_steps_the_animation_by_the_cap() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        assert!(
            (step_time_scale(&mut scale, &AnimationPause::default(), time.is_paused(), &mut time, 0.5) - 0.1).abs()
                < 1e-7
        );
    }

    /// The clip systems read the animation's step and the world's `Time` is whole again after them.
    #[test]
    fn the_clip_systems_read_the_animation_step_and_the_world_time_comes_back() {
        #[derive(Resource, Default)]
        struct Seen(Vec<f32>);
        let mut app = App::new();
        app.init_resource::<Seen>()
            .insert_resource(Time::<()>::default())
            .add_plugins(FrameOrderPlugin)
            .add_systems(
                PostUpdate,
                (
                    (|time: Res<Time>, mut s: ResMut<Seen>| s.0.push(time.delta_secs()))
                        .after(animation_time_in)
                        .before(animation_time_out),
                    (|time: Res<Time>, mut s: ResMut<Seen>| s.0.push(time.delta_secs())).after(animation_time_out),
                ),
            )
            .add_systems(
                PostUpdate,
                (|mut t: ResMut<Time>| t.advance_by(std::time::Duration::from_millis(20))).before(animation_time_in),
            );
        app.world_mut().resource_mut::<AnimationStep>().0 = 0.005;
        app.update();
        let seen = &app.world().resource::<Seen>().0;
        assert!((seen[0] - 0.005).abs() < 1e-6, "{seen:?}");
        assert!((seen[1] - 0.02).abs() < 1e-6, "{seen:?}");
    }

    /// The real systems, added by their own plugins, build into one schedule with the frame's order and no cycle among the
    /// edges this file's sets add to the older ones (a cycle panics when the schedule first runs).
    #[test]
    fn the_real_update_schedule_builds_with_the_frames_sets() {
        let mut app = App::new();
        app.add_plugins((
            FrameOrderPlugin,
            crate::scripting::ScriptPlugin,
            crate::movement::walk::WalkPlugin,
            crate::creature::tilt::TiltPlugin,
            crate::creature::root_motion::RootMotionPlugin,
            crate::creature::clip_events::ClipEventsPlugin,
            crate::camera::GameCameraPlugin,
            // The aim and effect systems run in the full schedule, which must have no ordering cycle.
            crate::input::aim::AimPlugin,
            crate::render::vfx::VfxPlugin,
        ));
        let check = |schedule: &mut Schedule, world: &mut World| {
            if let Err(e) = schedule.initialize(world) {
                let names: Vec<String> = schedule
                    .graph()
                    .systems
                    .iter()
                    .map(|(k, s, _)| format!("{k:?} {}", s.name()))
                    .collect();
                panic!(
                    "the {:?} schedule has a cycle: {e:?}\n{}",
                    schedule.label(),
                    names.join("\n")
                );
            }
        };
        app.world_mut()
            .schedule_scope(Update, |world, schedule| check(schedule, world));
        // The world frame's host parts run as their own schedules.
        app.world_mut()
            .schedule_scope(crate::scripting::world_pass::ClientPass, |world, schedule| {
                check(schedule, world)
            });
        // (The switch's host part has systems only where the conversations' and the party's plugins are added.)
        let _ = app
            .world_mut()
            .try_schedule_scope(crate::scripting::world_pass::FrameSwitched, |world, schedule| {
                check(schedule, world)
            });
    }
}
