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
//!    `UpdateCamera`, the rig and its shake, then `LodManager::Update` 0x00619060): [`ModeUpdateSet`]. The scene's
//!    camera takes the rig's pose there too (`FrameUpdate`'s `SetPositionOrientation`, 0x005D76ED, as the mode's update
//!    returns: `crate::camera::CameraUpdateSet`), so the interface's update projects through this frame's camera.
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
//! The game's pause and the world's clock: Bevy steps `Time<Virtual>` in `First`, before the frame's input is
//! dispatched, where the exe's `Advance` follows `DispatchInput`. A pause therefore stands the clock in two places:
//! `freeze_world_step` as the pause is made, anywhere in the frame, which takes the frame's step back out of the
//! clock's `delta` (`SetFrozen` 0x00A359E0), and [`follow_pause`] at the next frame's head, which keeps Bevy from
//! stepping a paused clock (0x005D757E).
//!
//! Not pipelined away: the exe's render is pipelined with the simulation as Bevy's is, so `PipelinedRenderingPlugin`
//! stays on. `TickScene` (0x0052A090) waits for the render thread (`WaitForRenderThread` 0x00527840,
//! `RenderCommandProcessorTask:: DrainAndReset`) only once a frame, after the scene's animation, face and object
//! updates, before the emitters (the `frameFirst` branch, 0x0052A116), and the frame's draw commands go to a command
//! ring that `ThreadedGraphicsDriver` fills (0x00A228C0 `Present`, 0x00A233A0 `PresentSurface`: a wait only when the
//! ring is full). So frame N's render runs while frame N+1's input, world pass and camera are computed: the picture
//! shown is one frame behind the input read, in the exe as here.

mod clocks;
pub(crate) mod fps_limit;
mod order_check;

use bevy::prelude::*;
use paragon_plugin::{ModStage, ParagonModHostPlugin};

pub use clocks::{
    Animation, Frame, WORLD_FRAME_MAX_SECONDS, set_world_speed, step_animation_clock, step_frame_clock, world_frame_max,
};
pub use order_check::unordered_world_writers;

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

/// Explicit phases within [`InterfaceUpdateSet`] so loading-screen state, view producers, the shared
/// GUI tree refresh, movie presentation (`drive`), and post-drive handlers execute in a deterministic DAG.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InterfacePhase {
    /// Loading-screen preparation and state machine (`prepare_load_screen`, `LoadScreenUpdate`).
    LoadScreen,
    /// Producers that populate view state, panels, portraits, stages, and floaties before tree refresh.
    Views,
    /// Shared GUI data-tree refresh (`refresh_tree -> refreshed`).
    TreeRefresh,
    /// Write-back, mod-movie sync, over-frame toggle, and Ruffle movie execution (`drive`).
    Present,
    /// Post-drive handlers consuming movie messages, screen transitions, actions, and picker/map travel.
    PostDrive,
}

/// Explicit phases within `Last` so teardown, save/load jobs, world transitions, the end-of-frame
/// presentation gate, and screenshot capture execute in a deterministic DAG.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LastPhase {
    /// Despawn drawings for destroyed script objects before any transition or load builds the next area.
    Despawn,
    /// Save/load job dispatch and in-progress save advancement.
    Jobs,
    /// Multi-frame world loading (`run_world_load`).
    WorldLoad,
    /// End-of-frame presentation gate (`sync_blank_frame`), strictly after all world swaps and load state mutations.
    PresentGate,
    /// Frame screenshot queuing and capture, after presentation and world-swap state are finalized.
    Screenshot,
}

/// `FrameStep` (0x004025C0), called by `EclipseGame::Update` (0x00412EB0) after `FrameUpdate` and before `UpdateGUI`:
/// the frame clock's update ([`frame_step`]), then the animation manager's from it (the script world's
/// `step_animation`). After the mode's update and the time scale's fade, before the interface's update.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameStepSet;

/// Systems that read or mutate live area/world ECS state and are paused at the schedule level while a
/// multi-frame world load ([`crate::world::transition::ActiveLoad`]) is in progress.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorldLiveSet;

pub struct FrameOrderPlugin;

impl Plugin for FrameOrderPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<ParagonModHostPlugin>() {
            app.add_plugins(ParagonModHostPlugin);
        }
        app.init_resource::<Time>()
            .init_resource::<Time<Frame>>()
            .init_resource::<Time<Animation>>()
            .init_resource::<Time<Virtual>>()
            .init_resource::<fps_limit::FramePacer>()
            .add_systems(First, fps_limit::pace_frame.before(bevy::time::TimeSystems))
            .add_observer(freeze_world_step)
            .configure_sets(
                Update,
                WorldLiveSet.run_if(not(resource_exists::<crate::world::transition::ActiveLoad>)),
            )
            .configure_sets(
                Update,
                (InputDispatchSet, WorldPassSet, ModeUpdateSet, InterfaceUpdateSet).chain(),
            )
            .configure_sets(
                Update,
                (
                    InterfacePhase::LoadScreen,
                    InterfacePhase::Views,
                    InterfacePhase::TreeRefresh,
                    InterfacePhase::Present,
                    InterfacePhase::PostDrive,
                )
                    .chain()
                    .in_set(InterfaceUpdateSet),
            )
            .configure_sets(
                Last,
                (
                    LastPhase::Despawn,
                    LastPhase::Jobs,
                    LastPhase::WorldLoad,
                    LastPhase::PresentGate,
                    LastPhase::Screenshot,
                )
                    .chain(),
            )
            .configure_sets(
                Update,
                (
                    InputDispatchSet.in_set(ModStage::InputDispatch),
                    WorldPassSet.in_set(ModStage::WorldTick),
                    ModeUpdateSet.in_set(ModStage::ModeUpdate),
                    FrameStepSet.in_set(ModStage::FrameStep),
                    InterfaceUpdateSet.in_set(ModStage::InterfaceUpdate),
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
                        // Clip callbacks include deferred commands that read this animation step.
                        .after(bevy::app::AnimationSystems)
                        .after(animation_time_in)
                        .before(TransformSystems::Propagate),
                ),
            );
    }
}

/// The world's clock follows the game's pause at the head of the frame, before Bevy steps it (`First`, before
/// `TimeSystems`): the exe skips its world timer's `Advance` at the frame's head while the game is paused
/// (0x005D757E), so a paused frame steps nothing. A pause made in the course of a frame is `freeze_world_step`'s,
/// which stands the clock as it is made; this keeps the clock to a pause that came with no change told (a world put in
/// whole, a load's). The world's clock is the one part of the rules' world this reads. A cutscene's hold, which also
/// stops the exe's clocks, is the world's `held`: the clock goes on under it so the cut's figures move, and the
/// world's time stands by itself (core's `World::advance_clock`). A mode that runs no world (the party picker) stands
/// nothing: `FrameUpdate` advances the world timer in every mode.
pub fn follow_pause(
    world_clock: Option<Res<paragon_core::world::state::timer::WorldClock>>,
    mut clock: ResMut<Time<Virtual>>,
    frame: Option<ResMut<Time<Frame>>>,
) {
    // Unfreeze resets the timer's baseline without supplying a step (0x00A359FC).
    if let Some(mut frame) = frame {
        frame.context_mut().world_stopped_at_start = world_clock.as_ref().is_some_and(|c| c.world_clocks_stopped());
    }
    let stands = world_clock.is_some_and(|c| c.paused());
    if stands != clock.is_paused() {
        if stands {
            clock.pause();
        } else {
            clock.unpause();
        }
    }
}

/// Part of `CClientExoApp::SetWorldClocksStopped` (0x005D5540): the world timer's freeze and thaw where the game's
/// pause makes them (`SetPaused` 0x005D6740), inside the call, as core tells the pause's change. Paused:
/// `WorldTimer::Freeze` (0x00A35DE0) ends in `SetFrozen` (0x00A359E0), which zeroes the timer's step at once, so
/// everything that asks the world's step in the rest of the frame (the world pass after a pause from the input's
/// dispatch, the time scale's fade, the interface's floaties) is answered 0, whatever the frame had stepped;
/// `FrameUpdate` then skips `Advance` while the pause lasts (0x005D757E). Unpaused: `Unfreeze` (0x00A35E20) only moves
/// the timer's baseline to now, so the frame of the unpause still steps nothing and the next steps the time since.
///
/// The frame's step stays in the clock's total, which Bevy's `Time` does not take back: the world's time is read
/// through core's `WorldClock::advance`, which holds `now` from this frame on. A cutscene's hold makes no pause's
/// change and does not pass here ([`follow_pause`]). Left: the exe's step in the frame of an unpause from the input's
/// dispatch is the microseconds between the unfreeze and `Advance`, here 0, which holds the time scale's fade for that
/// one frame (0x005D778E).
fn freeze_world_step(
    change: On<paragon_core::world::state::timer::PauseChanged>,
    mut clock: ResMut<Time<Virtual>>,
    mut time: ResMut<Time>,
) {
    if !change.paused {
        clock.unpause();
        return;
    }
    // The generic `Time` is the world's except while the clips borrow it for the animation's step
    // (`animation_time_in`), which `animation_time_out` ends by copying the world's back.
    let worlds = time.delta() == clock.delta() && time.elapsed() == clock.elapsed();
    clock.pause();
    clock.advance_by(std::time::Duration::ZERO);
    if worlds {
        *time = clock.as_generic();
    }
}

/// The world's clock as the app starts it (`EC::WorldTimer::Update` 0x00A358F0): at speed 1, a frame of at most
/// [`world_frame_max()`], so below 10 fps the world runs slow rather than leaping. Bevy's own cap is 0.25 s;
/// `TimePlugin` keeps a `Time<Virtual>` already there.
///
/// The wrap period is set to [`std::time::Duration::MAX`] because vanilla's `ApplicationTime` (`g_graphics+0x40`,
/// slot 25 `0x0052AE80`) never wraps, whereas Bevy's default 3600 s wrap resets `globals.time`
/// (`elapsed_secs_wrapped()`) every hour and snaps water, clouds, lava, and tree sway.
pub fn world_clock() -> Time<Virtual> {
    let mut clock = Time::<Virtual>::from_max_delta(world_frame_max());
    clock.set_wrap_period(std::time::Duration::MAX);
    clock
}

/// `FrameStep`'s update of the frame clock (0x004025C0) at the machine's clock now, or at the instant a test gave.
pub fn frame_step(mut clock: ResMut<Time<Frame>>) {
    let now = clock.context_mut().next.take().unwrap_or_else(std::time::Instant::now);
    step_frame_clock(&mut clock, now);
}

/// The game's time scale for the frame (`CClientExoApp::FrameUpdate` 0x005D7560, after the mode's update): the fade
/// advances by `frame`, the frame clock's step as `FrameUpdate` reads it before `FrameStep` updates the clock
/// (0x005D759B). The caller supplies zero on a freeze or thaw. A zero world step also holds the fade
/// (`GetDeltaSeconds() == 0` at 0x005D778E–0x005D779D). A value of 0 or more is
/// the world timer's speed (+0x54, which its next `Advance` takes: Bevy's relative speed, applied at the next `First`).
/// The animation manager takes the same value as its scale in this same frame ([`step_animation_clock`]).
pub(crate) fn advance_time_scale(
    scale: &mut paragon_core::app::time_scale::TimeScale,
    time: &mut Time<Virtual>,
    frame: f32,
    multiplier: f32,
) -> f32 {
    scale.advance(if time.delta().is_zero() { 0.0 } else { frame });
    // A neutral override keeps the engine's unbounded scale. Only a mod changing a
    // non-negative scale imposes the mod speed limit; negative engine speeds reach
    // animation alone without being zeroed into the world timer.
    let mut current = scale.current();
    if current >= 0.0 && multiplier != 1.0 {
        current = (current * multiplier).clamp(0.0, 8.0);
    }
    if current >= 0.0 && time.relative_speed() != current {
        set_world_speed(time, current);
    }
    current
}

/// The clip systems' `Time` is the animation clock's for the frame: the world's moved on by the step `FrameStep` gives
/// `AnimationManager::Update` (0x0080E280). The world's own elapsed time is kept under it for the `PostUpdate` systems
/// that read `Time` beside the clips (the face's clock), which [`animation_time_out`] puts back whole.
fn animation_time_in(animation: Res<Time<Animation>>, mut time: ResMut<Time>) {
    let delta = animation.delta();
    if !delta.is_zero() || !time.delta().is_zero() {
        time.advance_by(delta);
    } else {
        // A zero step can still refresh the wrapped time after a wrap-period change.
        let wrapped = time.elapsed_wrapped();
        time.bypass_change_detection().advance_by(delta);
        if time.elapsed_wrapped() != wrapped {
            time.set_changed();
        }
    }
}

/// The world's `Time` put back after the clips are stepped, as Bevy's `run_fixed_main_schedule` gives it back: the
/// world clock's.
fn animation_time_out(mut time: ResMut<Time>, world: Res<Time<Virtual>>) {
    if time.delta() != world.delta()
        || time.elapsed() != world.elapsed()
        || time.wrap_period() != world.wrap_period()
        || time.elapsed_wrapped() != world.elapsed_wrapped()
    {
        *time = world.as_generic();
    }
}

/// Whether `PARAGON_ORDER_CHECK` asks for [`log_unordered_world_writers`].
fn order_check_asked(settings: Option<Res<crate::settings::Settings>>) -> bool {
    settings.is_some_and(|s| s.diagnostics.order_check)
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

#[cfg(test)]
mod order_tests;

#[cfg(test)]
mod tests;
