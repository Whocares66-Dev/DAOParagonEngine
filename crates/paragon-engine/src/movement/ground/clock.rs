//! The physics scene clock and its Bevy integration.

use bevy::prelude::*;
use paragon_core::world::state::timer::WorldClock;

/// The physics scene's clock this frame (core's [`paragon_core::physics::physics_scene::SceneClock`]): the substeps of
/// [`paragon_core::physics::physics_scene::MAX_TIMESTEP`] the scene takes, which its cloth, its physics particles and
/// its trigger reports advance by.
#[derive(Resource, Default)]
pub struct PhysicsStep {
    clock: paragon_core::physics::physics_scene::SceneClock,
    /// The substeps taken this frame.
    pub substeps: u32,
    /// Gameplay reports stand during a cut even while the scene steps. A running frame can also have zero substeps.
    pub(crate) reports_paused: bool,
}

impl PhysicsStep {
    /// The time the scene stepped by this frame.
    pub fn seconds(&self) -> f32 {
        self.substeps as f32 * paragon_core::physics::physics_scene::MAX_TIMESTEP
    }
}

/// The frame's step of the physics scene's clock ([`simulate_physics`]) in `Update`: after the input's dispatch and the
/// world pass, whose pause and mode switch stop and start the scene (`SetWorldClocksStopped` 0x005D5540 from
/// `DispatchInput` and from `SwitchMode`'s enters and leaves, both ahead of `TickScene` 0x0052A090 in the frame), and
/// before what advances by the step. A reader of [`PhysicsStep`] in `Update` orders itself after this set; the
/// readers of `PostUpdate` follow it by their schedule.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PhysicsClockSet;

/// Puts the physics scene's parts in the frame, once whichever plugin asks first: its clock ([`simulate_physics`])
/// after the world pass, and ahead of the pass the shapes of its placeables written as their states have them.
pub struct PhysicsClockPlugin;

impl Plugin for PhysicsClockPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PhysicsStep>()
            // The trigger report follows the placeables' shapes (world/interact.rs), so the step before them is
            // before it too.
            .configure_sets(
                Update,
                PhysicsClockSet
                    .after(crate::frame::WorldPassSet)
                    .before(super::placeable_shapes)
                    .before(crate::frame::ModeUpdateSet),
            )
            .add_systems(Update, simulate_physics.in_set(PhysicsClockSet))
            // The scene's other part of the frame: the placeables' shapes follow their states before the world pass
            // reads the scene (`placeable_blocking`), as the exe's follow them in the call that changes a state.
            .add_systems(
                Update,
                super::placeables::placeable_blocking
                    .in_set(crate::frame::WorldLiveSet)
                    .after(crate::frame::InputDispatchSet)
                    .before(crate::frame::WorldPassSet),
            );
    }
}

#[cfg(test)]
impl PhysicsClockPlugin {
    /// The system that steps the physics scene's clock.
    pub(crate) fn simulate_system() -> std::any::TypeId {
        IntoSystem::into_system(simulate_physics).system_type()
    }

    /// The system that writes the placeables' shapes ahead of the world pass.
    pub(crate) fn placeable_blocking_system() -> std::any::TypeId {
        IntoSystem::into_system(super::placeables::placeable_blocking).system_type()
    }
}

/// `PhysicsScene::Simulate` (0x0082CCC0) once per frame. `SetWorldClocksStopped` (0x005D5540) pauses both the
/// animation manager and scene. `GameModeCutscene::Enter` (0x00692980) immediately resumes both while the world
/// stays held. During the hold their pause states agree even if a later clock transition pauses them again.
/// Character creation resumes only animation, so outside a cut the scene follows the world clocks.
///
/// The step is the physics manager's own timer's (`PhysicsManager::PhysicsManager` 0x00819310 makes it an
/// `EC::ITimer`, which `PhysicsWorld::BeginUpdate` 0x008370C0 updates each frame and `Simulate` takes its delta
/// from): the machine's time since the last frame, which neither the game's time scale nor the world timer's cap of
/// a frame reaches, in a cut and out of one. Where the app keeps no real clock (a headless one), the world's `Time`
/// stands for it.
///
/// Left: a pause the mode's update or the interface asks later in the frame (a screen opened) stops the scene from
/// the next frame's step, where the exe's `UpdatePhysics` (in `TickScene` 0x0052A090, after `UpdateGUI`) already
/// finds the scene paused; the trigger report, which advances by this step, runs before the mode's update.
fn simulate_physics(
    real: Option<Res<Time<Real>>>,
    time: Option<Res<Time>>,
    clock: Option<Res<WorldClock>>,
    mut step: ResMut<PhysicsStep>,
) {
    let elapsed = real
        .as_deref()
        .map(Time::delta_secs)
        .or_else(|| time.as_deref().map(Time::delta_secs))
        .unwrap_or(0.0);
    let stopped = clock.as_deref().is_some_and(WorldClock::world_clocks_stopped);
    let cut = clock.as_deref().filter(|clock| clock.world_held());
    let paused = cut.map_or(stopped, |clock| clock.animation_pause.paused());
    let substeps = step.bypass_change_detection().clock.simulate(elapsed, paused);
    step.reborrow()
        .map_unchanged(|step| &mut step.reports_paused)
        .set_if_neq(stopped || cut.is_some());
    step.map_unchanged(|step| &mut step.substeps).set_if_neq(substeps);
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::physics::physics_scene::MAX_TIMESTEP;
    use std::time::Duration;

    /// Where in the frame a test changes the world's clocks, and what it does there.
    #[derive(Resource, Default)]
    struct Ask(Option<fn(&mut WorldClock)>);

    /// The physics clock in a frame with the frame's sets, the machine's clock stepping one substep a frame and the
    /// world's `Time` stepping `world` a frame, with a system of the input's dispatch that makes the change asked.
    fn app(world: Duration) -> App {
        let mut app = App::new();
        let mut real = Time::<Real>::default();
        real.advance_by(Duration::from_secs_f32(MAX_TIMESTEP));
        let mut time = Time::<()>::default();
        time.advance_by(world);
        app.insert_resource(real)
            .insert_resource(time)
            .init_resource::<WorldClock>()
            .init_resource::<Ask>()
            .add_plugins((crate::frame::FrameOrderPlugin, PhysicsClockPlugin))
            .add_systems(
                Update,
                (|mut ask: ResMut<Ask>, mut clock: ResMut<WorldClock>| {
                    if let Some(change) = ask.0.take() {
                        change(&mut clock);
                    }
                })
                .in_set(crate::frame::InputDispatchSet),
            );
        app
    }

    fn substeps(app: &mut App, ask: Option<fn(&mut WorldClock)>) -> u32 {
        app.world_mut().resource_mut::<Ask>().0 = ask;
        app.update();
        app.world().resource::<PhysicsStep>().substeps
    }

    /// When the input's dispatch stops the world's clocks, the physics scene shall take no substep in that same
    /// frame, and when it starts them again the scene shall step in that same frame. [SetWorldClocksStopped
    /// 0x005D5540 from DispatchInput 0x00412EB0, ahead of TickScene 0x0052A090's UpdatePhysics; PhysicsScene::Simulate
    /// 0x0082CCC0: a paused scene is handed 0]
    #[test]
    fn a_stop_from_the_frames_dispatch_stops_the_scene_that_frame_and_a_start_steps_it() {
        let mut app = app(Duration::from_secs_f32(MAX_TIMESTEP));
        assert_eq!(substeps(&mut app, None), 1, "running");
        assert_eq!(
            substeps(&mut app, Some(|clock| clock.set_world_clocks_stopped(true))),
            0,
            "the frame of the stop"
        );
        assert!(app.world().resource::<PhysicsStep>().reports_paused);
        assert_eq!(substeps(&mut app, None), 0, "stopped");
        assert_eq!(
            substeps(&mut app, Some(|clock| clock.set_world_clocks_stopped(false))),
            1,
            "the frame of the start"
        );
        assert!(!app.world().resource::<PhysicsStep>().reports_paused);
    }

    /// While the world's clock steps nothing, or a scaled part of the frame, and the world's clocks are not stopped,
    /// the physics scene shall step by the machine's time. [PhysicsManager::PhysicsManager 0x00819310: an
    /// `EC::ITimer` of its own; PhysicsScene::Simulate 0x0082CCC0 reads its delta, not the world timer's]
    #[test]
    fn the_scene_steps_by_the_machines_time_whatever_the_worlds_clock_steps() {
        for world in [Duration::ZERO, Duration::from_secs_f32(MAX_TIMESTEP / 4.0)] {
            let mut app = app(world);
            for frame in 0..3 {
                assert_eq!(
                    substeps(&mut app, None),
                    1,
                    "frame {frame} with the world stepping {world:?}"
                );
            }
        }
    }

    /// Where the app keeps no real clock, the scene shall step by the world's `Time`.
    #[test]
    fn with_no_real_clock_the_scene_steps_by_the_worlds_time() {
        let mut app = app(Duration::from_secs_f32(MAX_TIMESTEP));
        app.world_mut().remove_resource::<Time<Real>>();
        assert_eq!(substeps(&mut app, None), 1);
    }
}
