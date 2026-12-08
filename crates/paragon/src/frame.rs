//! The order of one frame's effects in `Update`, as the exe's frame loop has it (`EclipseGame::Update` 0x00412EB0, read
//! in the audits order-animation-frame.md, order-camera-frame.md and order-render-frame.md), as public system sets that
//! the rest of the app orders against, and the animation clock's own step.
//!
//! The frame, vanilla (F1 to F5) and the sets that stand for it:
//! 1. F1 `DispatchInput` (0x00412EB0): the input's messages are handled before the world. [`InputDispatchSet`] is where
//!    a system that turns input into orders for the world goes (nothing sits in it yet: the click has to follow the
//!    HUD's pick, which follows the interface's update, F5; see [`ModeUpdateSet`]).
//! 2. F3 `CClientExoApp::FrameUpdate` (0x005D7560) -> `GameModeController::Update` (0x00641F90), the world's frame, in
//!    [`WorldPassSet`]: core's walk of it (`paragon_core::frame`, its order declared once), run by
//!    `scripting::world_pass::world_frame`, whose host parts are schedules of their own. The client pass's
//!    (`scripting::world_pass::ClientPass`):
//!    - V3b each creature's clip events first: `CCObject::DispatchAnimationEvents` (0x0069A600), the first thing of
//!      `RefreshIsInParty` (0x006BD4D0), before its own movement and every creature's AI of the frame, throttled or
//!      not. The readers of the clips' events are in [`ClipEventSet`], first in the client pass.
//!    - V3c the movement controller, root motion (`ApplyRootMotion` 0x006A3150, in `UpdateMovement` 0x006BB890), body
//!      tilt (0x006A7AE0); the commands are the creatures' updates after the drain.
//! 3. After the world pass, the mode's update (`GameModeExplore::Update` 0x00712F90: the cursor's pick,
//!    `UpdatePlayerSteering`, whose orders are first stepped next frame) and `GameMode::Update` (0x00694640:
//!    `UpdateCamera`, the rig and its shake, then `LodManager::Update` 0x00619060): [`ModeUpdateSet`].
//! 4. FrameUpdate's tail: the fade's scale given to the world timer and to the animation manager (`SetTimeScale`, slot
//!    0x18), F4 `FrameStep` (0x004025C0) stepping the animation clock with it the same frame, F5 `UpdateGUI` before the
//!    scenes' tick: the interface's update is after the mode's ([`InterfaceUpdateSet`]).
//!
//! Every system of `Update` that writes the script world has its place in this order: before the world pass
//! ([`InputDispatchSet`]), in it, or after it (`.after(WorldPassSet)` for what the app does with what the pass asked,
//! [`ModeUpdateSet`], [`InterfaceUpdateSet`]). [`unordered_world_writers`] lists the pairs that have none
//! (`PARAGON_ORDER_CHECK` logs them at start).
//!
//! The animation clock: `AnimationManager::Update` (0x0080E280) steps by `min(now - last, 0.1) x scale`, the scale
//! being what `FrameUpdate` has just set from the fade, so a change of the scale is seen by the clips in the frame it
//! is made; the world timer's `Update` (0x00A358F0) caps its frame at the same 0.1 s but multiplies by the speed stored
//! a frame before. Bevy's `Time` is the world's (`Time<Virtual>`, capped at 100 ms in main.rs, and `set_relative_speed`
//! taking effect at the next frame's `First`, as the timer's speed does); the frame clock and the animation manager's
//! are two clocks of our own on Bevy's `Time<T>`, `Time<`[`Frame`]`>` and `Time<`[`Animation`]`>`, both stepped in
//! [`FrameStepSet`], and `animation_time_in` gives the clip systems the animation's step as their `Time`.
//!
//! Not pipelined away: the exe's render is pipelined with the simulation as Bevy's is, so `PipelinedRenderingPlugin`
//! stays on. `TickScene` (0x0052A090) waits for the render thread (`WaitForRenderThread` 0x00527840,
//! `RenderCommandProcessorTask:: DrainAndReset`) only once a frame, after the scene's animation, face and object
//! updates, before the emitters (the `frameFirst` branch, 0x0052A116), and the frame's draw commands go to a command
//! ring that `ThreadedGraphicsDriver` fills (0x00A228C0 `Present`, 0x00A233A0 `PresentSurface`: a wait only when the
//! ring is full). So frame N's render runs while frame N+1's input, world pass and camera are computed: the picture
//! shown is one frame behind the input read, in the exe as here.

use bevy::prelude::*;
use paragon_plugin::{ModStage, ParagonModHostPlugin};

/// The input's messages turned into orders (F1, `DispatchInput` 0x00412EB0), before the world pass.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InputDispatchSet;

/// The readers of a clip's events (the `OnAnimationEvent` handlers of `CCObject::DispatchAnimationEvents` 0x0069A600,
/// V3b): the movement controller's events 25 and 26, a node hidden or shown (0x27 and 0x28), a visual effect played
/// once (0x26) and the game speed (0x21). They run first in the client pass (`scripting::world_pass::ClientPass`), the
/// events of the last frame's animation tick being delivered before any creature's controller or AI of this frame, and
/// the game speed before the time scale is taken (`game_time_scale`, after the mode's update).
/// The events are written in `PostUpdate` (Bevy's `advance_animations`), so each is read one frame on, as the exe's are
/// (produced by the animation tick F5a, delivered at F3 of the next frame).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClipEventSet;

/// The world's frame (`GameModeController::Update` 0x00641F90, V3 to V8: the switch, the client pass with the movement
/// controller, the root motion and the body tilt, the drain, the creatures' commands and AI), then what the app does
/// with what it asked.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct WorldPassSet;

/// The mode's update after the world pass (`GameModeExplore::Update` 0x00712F90 and `GameMode::Update` 0x00694640): the
/// camera's controller and its shake, the player's steering, and `LodManager::Update` (0x00619060) after the camera.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModeUpdateSet;

/// The interface's update (F5, `UpdateGUI` 0x0052A470 in `UpdateFrame`, after `FrameUpdate` and `FrameStep`): the
/// movies advanced, what they send handled as they send it, the screens' views made of the world the frame left. After
/// the mode's update.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InterfaceUpdateSet;

/// `FrameStep` (0x004025C0), called by `EclipseGame::Update` (0x00412EB0) after `FrameUpdate` and before `UpdateGUI`:
/// the frame clock's update ([`frame_step`]), then the animation manager's from it (the script world's
/// `step_animation`). After the mode's update and the time scale's fade, before the interface's update.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrameStepSet;

/// The frame clock (`EclipseGame` +0xB4, an `ITimer`) as the context of Bevy's `Time<Frame>`: `FrameStep` (0x004025C0)
/// updates it once a frame, after `CClientExoApp::FrameUpdate` and before the animation manager's update, by the real
/// time since its last update (`ITimer::Update` 0x004CB160, from `Clock::Microseconds`, with no cap), and nothing
/// pauses it. Its step therefore spans the last frame's drawing and this frame's update: what reads it before
/// [`FrameStepSet`] reads the step the frame before left (`FrameUpdate` reads the clock at 0x005D759B, before
/// `FrameStep` at 0x00412FD4), what reads it after the step made this frame.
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

pub struct FrameOrderPlugin;

impl Plugin for FrameOrderPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<ParagonModHostPlugin>() {
            app.add_plugins(ParagonModHostPlugin);
        }
        app.init_resource::<Time<Frame>>()
            .init_resource::<Time<Animation>>()
            .init_resource::<Time<Virtual>>()
            .configure_sets(
                Update,
                (InputDispatchSet, WorldPassSet, ModeUpdateSet, InterfaceUpdateSet).chain(),
            )
            .configure_sets(
                Update,
                (
                    ModStage::PreWorldTick.after(InputDispatchSet),
                    WorldPassSet.in_set(ModStage::WorldTick),
                    ModStage::PostWorldTick.before(ModeUpdateSet),
                ),
            )
            .configure_sets(Update, FrameStepSet.after(ModeUpdateSet).before(InterfaceUpdateSet))
            .add_systems(Update, frame_step.in_set(FrameStepSet))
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
/// them, by name: the frame of the exe is one chain of calls (`EclipseGame::Update` 0x00412EB0), so two such always
/// have an order there, and a pair without one here runs in whichever order the schedule's build happens to give. A
/// pair conflicts on a rules resource or component, or on the whole world. Bevy lists an exclusive conflict with no
/// component. In that case both systems must reach the rules, either through exclusive access or through one of the
/// registered resources or components.
pub fn unordered_world_writers(
    world: &mut World,
    label: impl bevy::ecs::schedule::ScheduleLabel,
) -> Vec<(String, String)> {
    use paragon_core::world::resources::*;

    world.schedule_scope(label, |world, schedule| {
        if let Err(error) = schedule.initialize(world) {
            panic!("the schedule does not build: {error}");
        }
        let mut rules = crate::scripting::rules::rules_components(world);
        rules.extend(
            [
                world.component_id::<ClipEvents>(),
                world.component_id::<SyncRequests>(),
                world.component_id::<CombatBody>(),
                world.component_id::<AreaObjects>(),
                world.component_id::<EventQueue>(),
                world.component_id::<CommandSequence>(),
                world.component_id::<DialogDeactivated>(),
                world.component_id::<VisibleOrder>(),
                world.component_id::<EventListeners>(),
                world.component_id::<PlotDepth>(),
                world.component_id::<PropertyDefinitions>(),
                world.component_id::<PartyProperties>(),
                world.component_id::<ReleasedWalkers>(),
                world.component_id::<OwedUpdates>(),
                world.component_id::<BarkClears>(),
                world.component_id::<CreaturePools>(),
                world.component_id::<AreaListIndex>(),
                world.component_id::<ModulePackages>(),
                world.component_id::<InventoryFlags>(),
                world.component_id::<ScriptDelivery>(),
                world.component_id::<WorldNotes>(),
                world.component_id::<PendingGameLoad>(),
            ]
            .into_iter()
            .flatten(),
        );
        if rules.is_empty() {
            return Vec::new();
        }
        // Each system's name, and whether it reaches the rules: exclusive, or with access to one of their components.
        let systems: bevy::platform::collections::HashMap<_, _> =
            schedule.systems_with_access().map_or_default(|systems| {
                systems
                    .map(|(key, system)| {
                        let reaches = match system.access() {
                            bevy::ecs::system::SystemAccess::Exclusive => true,
                            bevy::ecs::system::SystemAccess::Shared(access) => {
                                rules.iter().any(|&c| access.combined_access().has_read(c))
                            }
                            bevy::ecs::system::SystemAccess::None => false,
                        };
                        (key, (system.name(), reaches))
                    })
                    .collect()
            });
        let reaches = |key: &bevy::ecs::schedule::SystemKey| systems.get(key).is_some_and(|(_, reaches)| *reaches);
        let name = |key: &bevy::ecs::schedule::SystemKey| systems.get(key).map_or_default(|(name, _)| name.to_string());
        schedule
            .graph()
            .conflicting_systems()
            .0
            .iter()
            .filter(|(a, b, on)| {
                if on.is_empty() {
                    reaches(a) && reaches(b)
                } else {
                    on.iter().any(|c| rules.contains(c))
                }
            })
            .map(|(a, b, _)| (name(a), name(b)))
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

/// Whether the world's clock stands this frame: the game is paused (`CClientExoApp::SetPaused` 0x005D6740, which stops
/// the world timer through `SetWorldClocksStopped` 0x005D5540), or the app holds it ([`ClockHolds`]). A cutscene's
/// hold, which also stops the exe's clocks (`GameModeCutscene` 0x00692B17), is the world's `held`: the clock goes on
/// under it so the cut's figures move, and the world's time stands by itself (core's `World::advance_clock`).
pub fn clock_stands(game_paused: bool, holds: ClockHolds) -> bool {
    game_paused || holds.picker
}

/// The world's clock follows the game's pause at the head of the frame, before Bevy steps it (`First`, before
/// `TimeSystems`): the exe stops and starts its world timer only through `SetWorldClocksStopped` (0x005D5540) and skips
/// its `Advance` at the next frame's head while stopped (0x005D757E), so a pause asked anywhere in a frame stops the
/// next frame's step and none of this one's. Every reader in the frame asks the world's clock (`WorldClock::paused`),
/// not Bevy's. The world's clock is the one part of the rules' world this reads.
pub fn follow_pause(
    world_clock: Option<Res<paragon_core::world::state::timer::WorldClock>>,
    holds: Res<ClockHolds>,
    mut clock: ResMut<Time<Virtual>>,
) {
    let paused = world_clock.is_some_and(|c| c.paused());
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
/// [`world_frame_max()`], so below 10 fps the world runs slow rather than leaping. Bevy's own cap is 0.25 s;
/// `TimePlugin` keeps a `Time<Virtual>` already there.
pub fn world_clock() -> Time<Virtual> {
    Time::<Virtual>::from_max_delta(world_frame_max())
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

/// `FrameStep`'s update of the frame clock (0x004025C0) at the machine's clock now, or at the instant a test gave.
pub fn frame_step(mut clock: ResMut<Time<Frame>>) {
    let now = clock.context_mut().next.take().unwrap_or_else(std::time::Instant::now);
    step_frame_clock(&mut clock, now);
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

/// The game's time scale for the frame (`CClientExoApp::FrameUpdate` 0x005D7560, after the mode's update): the fade
/// advances by `frame`, the frame clock's step as `FrameUpdate` reads it before `FrameStep` updates the clock
/// (0x005D759B), none while the world timer's step is 0 (`stopped`: the world clocks stopped, the timer frozen with a
/// delta of 0, by the game's pause or a cutscene's hold); a value of 0 or more is the world timer's speed (+0x54, which
/// its next `Advance` takes: Bevy's relative speed, applied at the next `First`). The animation manager takes the same
/// value as its scale in this same frame ([`step_animation_clock`]).
pub fn advance_time_scale(
    scale: &mut paragon_core::app::time_scale::TimeScale,
    stopped: bool,
    time: &mut Time<Virtual>,
    frame: f32,
) {
    scale.advance(if stopped { 0.0 } else { frame });
    let current = scale.current();
    if current >= 0.0 && time.relative_speed() != current {
        set_world_speed(time, current);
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
    clock.context_mut().pause_independent = animation_step(frame, scale, false);
    let game = animation_step(frame, scale, paused);
    clock.advance_by(std::time::Duration::from_secs_f32(game.max(0.0)));
    game
}

/// The clip systems' `Time` is the animation clock's for the frame: the world's moved on by the step `FrameStep` gives
/// `AnimationManager::Update` (0x0080E280). The world's own elapsed time is kept under it for the `PostUpdate` systems
/// that read `Time` beside the clips (the face's clock), which [`animation_time_out`] puts back whole.
fn animation_time_in(animation: Res<Time<Animation>>, mut time: ResMut<Time>) {
    time.advance_by(animation.delta());
}

/// The world's `Time` put back after the clips are stepped, as Bevy's `run_fixed_main_schedule` gives it back: the
/// world clock's.
fn animation_time_out(mut time: ResMut<Time>, world: Res<Time<Virtual>>) {
    *time = world.as_generic();
}

#[cfg(test)]
mod order_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::app::time_scale::{AnimationPause, TimeScale};
    use std::time::Duration;

    #[test]
    fn the_order_check_includes_standalone_world_resources() {
        use paragon_core::world::resources::VisibleOrder;

        let mut app = App::new();
        app.init_resource::<VisibleOrder>()
            .add_systems(Update, (|_: ResMut<VisibleOrder>| {}, |_: Res<VisibleOrder>| {}));
        assert_eq!(unordered_world_writers(app.world_mut(), Update).len(), 1);
    }

    /// The frame's tail on a frame clock whose step before and after its update is the one `real`, the world timer
    /// stopped while `time` is paused: the fade ([`advance_time_scale`]), then the animation manager's update
    /// ([`step_animation_clock`]); answers its game step.
    fn step_time_scale(scale: &mut TimeScale, animations: AnimationPause, time: &mut Time<Virtual>, real: f32) -> f32 {
        advance_time_scale(scale, time.is_paused(), time, real);
        step_animation_clock(&mut Time::default(), real, scale.current(), animations.paused())
    }

    /// [`step_time_scale`] with the animation manager unpaused.
    fn step(scale: &mut TimeScale, time: &mut Time<Virtual>, real: f32) -> f32 {
        step_time_scale(scale, AnimationPause::default(), time, real)
    }

    /// `FrameUpdate` (0x005D7560) skips only the world timer's `Advance` while paused (0x005D757E) and gives the mode's
    /// update the frame clock's step (0x005D759B): with the world's clock paused, the mode's clock still runs, so the
    /// explore mode's pick goes on under a paused training step (#519).
    #[test]
    fn the_modes_clock_runs_while_the_world_is_paused() {
        #[derive(Resource, Default)]
        struct Seen(f32, f32);
        let mut app = super::order_tests::app();
        app.init_resource::<Seen>().insert_resource(world_clock()).add_systems(
            Update,
            (|mode: Res<Time<Frame>>, world: Res<Time<Virtual>>, mut seen: ResMut<Seen>| {
                seen.0 += mode.delta_secs();
                seen.1 += world.delta_secs();
            })
            .in_set(ModeUpdateSet),
        );
        let start = std::time::Instant::now();
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        for frame in 1..=3u32 {
            let at = start + Duration::from_millis(u64::from(frame) * 50);
            app.world_mut().resource_mut::<Time<Frame>>().context_mut().next = Some(at);
            app.update();
        }
        let seen = app.world().resource::<Seen>();
        assert!(seen.0 > 0.0, "the mode's clock stood still under the pause");
        assert_eq!(seen.1, 0.0, "the world's clock moved under the pause");
    }

    /// When the game is paused by any path, the world's clock shall step nothing from the next frame's head until the
    /// game is unpaused; the party picker's hold shall stand the clock with the game left unpaused.
    /// [`SetWorldClocksStopped` 0x005D5540; FrameUpdate's `Advance` skipped while stopped, 0x005D757E; slot 18
    /// 0x005C5E80]
    #[test]
    fn the_worlds_clock_follows_the_games_pause_at_the_frames_head() {
        use crate::scripting::rules::{rules, rules_into, rules_mut};
        let mut app = App::new();
        rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_plugins(bevy::time::TimePlugin)
            .init_resource::<ClockHolds>()
            .add_systems(First, follow_pause.before(bevy::time::TimeSystems));
        let stands = |app: &App| {
            let clock = app.world().resource::<Time<Virtual>>();
            (clock.is_paused(), clock.delta().is_zero())
        };
        app.update();
        assert!(!stands(&app).0, "running");
        rules_mut(app.world_mut()).set_paused(true);
        app.update();
        assert_eq!(stands(&app), (true, true), "paused: the frame steps nothing");
        rules_mut(app.world_mut()).set_paused(false);
        app.update();
        assert!(!stands(&app).0, "unpaused");
        app.world_mut().resource_mut::<ClockHolds>().picker = true;
        app.update();
        assert_eq!(stands(&app), (true, true), "the picker holds the clock");
        assert!(!rules(app.world()).paused(), "and pauses no game");
    }

    /// While a frame's update runs, the frame clock shall answer the step its last update left, and after `FrameStep`
    /// has updated it, the time since that update; its first update shall step by the time since the clock was made,
    /// before which it has no step to give. [CClientExoApp::FrameUpdate 0x005D7560: the read at 0x005D759B;
    /// EclipseGame::Update 0x00412EB0: FrameUpdate at 0x00412FAD, FrameStep at 0x00412FD4; ITimer::ITimer 0x004CB130;
    /// ITimer::Update 0x004CB160]
    #[test]
    fn the_frame_clock_answers_its_last_step_until_frame_step_updates_it() {
        /// The clock's step as a reader finds it: none while it has made none.
        fn delta_secs(clock: &Time<Frame>) -> Option<f32> {
            (!clock.delta().is_zero()).then(|| clock.delta_secs())
        }
        /// `FrameStep`'s update at `now`, answering the step it leaves.
        fn step_at(clock: &mut Time<Frame>, now: std::time::Instant) -> Option<f32> {
            step_frame_clock(clock, now);
            delta_secs(clock)
        }
        let start = std::time::Instant::now();
        let mut clock = Time::new_with(Frame::made_at(start));
        assert_eq!(delta_secs(&clock), None);
        // The first frame's FrameStep steps by the time since the clock was made.
        assert_eq!(step_at(&mut clock, start + Duration::from_millis(20)), Some(0.02));
        // The second frame's update reads that step until its FrameStep makes the next.
        assert_eq!(delta_secs(&clock), Some(0.02));
        assert_eq!(step_at(&mut clock, start + Duration::from_millis(40)), Some(0.02));
        // The third frame stalls for half a second: its update still reads the 20 ms, and the stall is the next
        // frame's.
        assert_eq!(delta_secs(&clock), Some(0.02));
        assert_eq!(step_at(&mut clock, start + Duration::from_millis(540)), Some(0.5));
        assert_eq!(delta_secs(&clock), Some(0.5));
    }

    /// While a frame's update runs, the mode's update shall read the step the frame clock's last update made, and what
    /// runs after `FrameStep` (the clips, in `PostUpdate`) the step its update made in this frame; a stall is the
    /// mode's a frame late. [CClientExoApp::FrameUpdate 0x005D7560: the read at 0x005D759B; EclipseGame::Update
    /// 0x00412EB0: FrameUpdate at 0x00412FAD, FrameStep 0x004025C0 at 0x00412FD4; ITimer::Update 0x004CB160]
    #[test]
    fn the_modes_update_reads_the_last_frames_step_and_the_clips_this_frames() {
        #[derive(Resource, Default)]
        struct Seen(Vec<(&'static str, f32)>);
        let start = std::time::Instant::now();
        let mut app = super::order_tests::app();
        // The frame clock made at the first frame's instant, so that frame's step is nothing.
        app.init_resource::<Seen>()
            .insert_resource(Time::new_with(Frame::made_at(start)))
            .add_systems(
                Update,
                (|clock: Res<Time<Frame>>, mut seen: ResMut<Seen>| seen.0.push(("mode", clock.delta_secs())))
                    .in_set(ModeUpdateSet),
            )
            .add_systems(PostUpdate, |clock: Res<Time<Frame>>, mut seen: ResMut<Seen>| {
                seen.0.push(("clips", clock.delta_secs()));
            });
        for ms in [0, 20, 520] {
            app.world_mut().resource_mut::<Time<Frame>>().context_mut().next = Some(start + Duration::from_millis(ms));
            app.update();
        }
        assert_eq!(
            app.world().resource::<Seen>().0,
            [
                ("mode", 0.0),
                ("clips", 0.0),
                ("mode", 0.0),
                ("clips", 0.02),
                ("mode", 0.02),
                ("clips", 0.5)
            ]
        );
    }

    /// `FrameUpdate` (0x005D7560) gives the animation manager the scale of the frame, which `FrameStep` (0x004025C0)
    /// steps by the same frame (0x0080E280), where the world timer takes the speed at its next `Advance` (0x00A358F0).
    #[test]
    fn a_scale_set_this_frame_steps_the_animation_this_frame_and_the_world_the_next() {
        let mut scale = TimeScale::default();
        scale.acquire(7);
        scale.animation_event("0.5", 7);
        let mut time = Time::<Virtual>::default();
        assert_eq!(time.relative_speed(), 1.0);
        let stepped = step(&mut scale, &mut time, 0.016);
        // The fade has begun to move (0x005CC4D0), so the scale is below 1 already: the clips take it now.
        assert!(scale.current() < 1.0);
        assert!((stepped - 0.016 * scale.current()).abs() < 1e-7, "{stepped}");
        // The world's own speed is set for its next frame's advance: Bevy takes it at the next `First`.
        assert_eq!(time.relative_speed(), scale.current());
        // Paused: no step for the animation (0x0080E280, +0x74).
        time.pause();
        let mut stopped = AnimationPause::default();
        stopped.clocks_stopped(true);
        assert_eq!(step_time_scale(&mut scale, stopped, &mut time, 0.016), 0.0);
    }

    /// Character creation's enter (0x00719540) pauses the game and then unpauses the animation manager (0x0071966D):
    /// the clips step while the world clock stands, until the clocks next change (`SetWorldClocksStopped` 0x005D5540
    /// hands only a change on), and the fade, which is the world timer's, stays.
    #[test]
    fn creations_unpause_steps_the_clips_under_a_paused_clock() {
        let mut scale = TimeScale::default();
        scale.set_time_scale(0.5, 1.0, None);
        let mut animations = AnimationPause::default();
        let mut time = Time::<Virtual>::default();
        time.pause();
        animations.clocks_stopped(true);
        animations.set_paused(false);
        assert!((step_time_scale(&mut scale, animations, &mut time, 0.016) - 0.016).abs() < 1e-7);
        assert!((scale.current() - 1.0).abs() < 1e-6, "the paused world holds the fade");
        // Without creation's unpause the same pause stops them.
        let mut animations = AnimationPause::default();
        animations.clocks_stopped(true);
        assert_eq!(step_time_scale(&mut scale, animations, &mut time, 0.016), 0.0);
    }

    /// `FrameUpdate` (0x005D77B3) advances the fade by the frame's seconds, once: a ramp of 1 s from 1 to 0.5 is half
    /// way along the sine ease (0x005CC4D0) after 0.5 s, at 0.75, and at its end after another.
    #[test]
    fn the_fade_advances_by_the_frames_seconds() {
        let mut scale = TimeScale::default();
        scale.set_time_scale(0.5, 1.0, None);
        let mut time = Time::<Virtual>::default();
        step(&mut scale, &mut time, 0.5);
        assert!((scale.current() - 0.75).abs() < 1e-6, "{}", scale.current());
        step(&mut scale, &mut time, 0.5);
        assert!((scale.current() - 0.5).abs() < 1e-6, "{}", scale.current());
    }

    /// `FrameUpdate` (0x005D778E to 0x005D77A1): where the world timer's step of the frame is 0, the paused game, the
    /// fade is advanced by 0 and a ramp under way stays where it is; it goes on when the game does.
    #[test]
    fn a_paused_game_holds_the_fade() {
        let mut scale = TimeScale::default();
        scale.set_time_scale(0.5, 1.0, None);
        let mut time = Time::<Virtual>::default();
        time.pause();
        step(&mut scale, &mut time, 0.5);
        step(&mut scale, &mut time, 0.5);
        assert!((scale.current() - 1.0).abs() < 1e-6, "{}", scale.current());
        time.unpause();
        step(&mut scale, &mut time, 0.5);
        assert!((scale.current() - 0.75).abs() < 1e-6, "{}", scale.current());
    }

    /// `FrameUpdate` (0x005D77C8 to 0x005D77D9): a fade value of 0 or more is stored as the world timer's speed
    /// (+0x54), 0 itself included (`TEST AH, 0x1`: only a value under 0 jumps the store).
    #[test]
    fn a_scale_of_zero_or_more_is_the_worlds_speed() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        scale.set_time_scale(0.25, 0.0, None);
        step(&mut scale, &mut time, 0.016);
        assert_eq!(time.relative_speed(), 0.25);
        scale.set_time_scale(0.0, 0.0, None);
        step(&mut scale, &mut time, 0.016);
        assert_eq!(time.relative_speed(), 0.0);
    }

    /// `FrameUpdate` (0x005D77D1): a fade value under 0 jumps over the store, so the world timer keeps the speed it
    /// had.
    #[test]
    fn a_scale_under_zero_leaves_the_worlds_speed() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        scale.set_time_scale(0.25, 0.0, None);
        step(&mut scale, &mut time, 0.016);
        scale.set_time_scale(-0.5, 0.0, None);
        step(&mut scale, &mut time, 0.016);
        assert_eq!(time.relative_speed(), 0.25);
    }

    /// `FrameUpdate` (0x005D77E0 to 0x005D77F6) hands the animation manager the fade's value after the sign test's two
    /// ways have joined: the clips' step of the frame is scaled by it whether it went to the world timer or not.
    #[test]
    fn the_animation_takes_the_scale_whatever_its_sign() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        let animations = AnimationPause::default();
        scale.set_time_scale(0.25, 0.0, None);
        assert!((step_time_scale(&mut scale, animations, &mut time, 0.016) - 0.016 * 0.25).abs() < 1e-7);
        scale.set_time_scale(-0.5, 0.0, None);
        assert!((step_time_scale(&mut scale, animations, &mut time, 0.016) - 0.016 * -0.5).abs() < 1e-7);
    }

    /// The world's clock as the app starts it and the machine's, which has been read once.
    fn clocks() -> (Time<Virtual>, Time<Real>) {
        let mut real = Time::<Real>::default();
        real.update_with_duration(Duration::ZERO);
        (world_clock(), real)
    }

    /// A frame `micros` after the last: the machine's clock read and the world's stepped, as Bevy's `First` does.
    /// Answers the world's step.
    fn frame(world: &mut Time<Virtual>, real: &mut Time<Real>, micros: u64) -> Duration {
        real.update_with_duration(Duration::from_micros(micros));
        bevy::time::update_virtual_time(&mut Time::default(), world, real);
        world.delta()
    }

    /// 0x00A358F6: a frozen timer answers 0 and its total stands, paused (the virtual clock) or held (the world's
    /// `now`).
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
        let stood = world.clock().now;
        world.set_held(true);
        frame(&mut clock, &mut real, 16_000);
        world.tick(clock.elapsed_secs_f64());
        assert_eq!(world.clock().now, stood);
    }

    /// 0x00A35931, 0x00A3595A: the frame is the clock's time since the last update's reading, each update's reading
    /// being where the next is measured from.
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

    /// 0x00A3595D to 0x00A35963: the step is the capped frame times the speed (+0x54), the cap taken before the
    /// product: a 150 ms frame at half speed steps 50 ms, not 75, and an 80 ms frame at double speed steps 160 ms, not
    /// 100.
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
        step(&mut scale, &mut clock, 0.016);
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
        step(&mut scale, &mut clock, 0.0);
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
            assert_eq!(world.clock().now, total.as_secs_f64());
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
        assert!((step(&mut scale, &mut time, 0.5) - 0.1).abs() < 1e-7);
    }

    /// The clip systems read the animation's step and the world's `Time` is whole again after them.
    #[test]
    fn the_clip_systems_read_the_animation_step_and_the_world_time_comes_back() {
        #[derive(Resource, Default)]
        struct Seen(Vec<f32>);
        let mut app = super::order_tests::app();
        app.init_resource::<Seen>()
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
                (|mut world: ResMut<Time<Virtual>>, mut t: ResMut<Time>| {
                    world.advance_by(std::time::Duration::from_millis(20));
                    *t = world.as_generic();
                })
                .before(animation_time_in),
            );
        app.world_mut()
            .resource_mut::<Time<Animation>>()
            .advance_by(std::time::Duration::from_secs_f32(0.005));
        app.update();
        let seen = &app.world().resource::<Seen>().0;
        assert!((seen[0] - 0.005).abs() < 1e-6, "{seen:?}");
        assert!((seen[1] - 0.02).abs() < 1e-6, "{seen:?}");
    }

    /// The real systems, added by their own plugins, build into one schedule with the frame's order and no cycle among
    /// the edges this file's sets add to the older ones (a cycle panics when the schedule first runs).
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
                check(schedule, world);
            });
        // (The switch's host part has systems only where the conversations' and the party's plugins are added.)
        let _ = app
            .world_mut()
            .try_schedule_scope(crate::scripting::world_pass::FrameSwitched, |world, schedule| {
                check(schedule, world);
            });
    }

    #[test]
    fn mod_stages_bracket_world_pass_between_input_and_mode_update() {
        #[derive(Resource, Default)]
        struct Log(Vec<&'static str>);

        let mut app = App::new();
        app.init_resource::<Log>().add_plugins(FrameOrderPlugin).add_systems(
            Update,
            (
                (|mut log: ResMut<Log>| log.0.push("input")).in_set(InputDispatchSet),
                (|mut log: ResMut<Log>| log.0.push("pre_mod")).in_set(ModStage::PreWorldTick),
                (|mut log: ResMut<Log>| log.0.push("world_pass")).in_set(WorldPassSet),
                (|mut log: ResMut<Log>| log.0.push("post_mod")).in_set(ModStage::PostWorldTick),
                (|mut log: ResMut<Log>| log.0.push("mode")).in_set(ModeUpdateSet),
            ),
        );
        app.world_mut().run_schedule(Update);
        assert!(app.world().contains_resource::<paragon_plugin::ModRegistry>());
        assert_eq!(
            app.world().resource::<Log>().0,
            vec!["input", "pre_mod", "world_pass", "post_mod", "mode"]
        );
    }
}
