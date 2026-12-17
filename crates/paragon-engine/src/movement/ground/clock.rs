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

/// Puts the physics scene's clock in the frame ([`simulate_physics`]), once whichever plugin asks first.
pub struct PhysicsClockPlugin;

impl Plugin for PhysicsClockPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PhysicsStep>()
            .add_systems(PreUpdate, simulate_physics);
    }
}

/// `PhysicsScene::Simulate` (0x0082CCC0) once per frame. `SetWorldClocksStopped` (0x005D5540) pauses both the
/// animation manager and scene. `GameModeCutscene::Enter` (0x00692980) immediately resumes both while the world
/// stays held. During the hold their pause states agree even if a later clock transition pauses them again.
/// Character creation resumes only animation, so outside a cut the scene follows the world clocks.
///
/// The cut uses the real frame delta (`PhysicsWorld::BeginUpdate` 0x008370C0) even when the game's pause has
/// stopped Bevy's virtual clock. Ordinary gameplay keeps its scaled frame delta.
fn simulate_physics(
    time: Option<Res<Time>>,
    real: Option<Res<Time<Real>>>,
    clock: Option<Res<WorldClock>>,
    mut step: ResMut<PhysicsStep>,
) {
    let frame = time.as_deref().map_or(0.0, Time::delta_secs);
    let stopped = clock.as_deref().is_some_and(WorldClock::world_clocks_stopped);
    let cut = clock.as_deref().filter(|clock| clock.world_held());
    let (elapsed, paused) = match cut {
        Some(clock) => (
            real.as_deref().map_or(frame, Time::delta_secs),
            clock.animation_pause.paused(),
        ),
        None => (frame, stopped),
    };
    let substeps = step.bypass_change_detection().clock.simulate(elapsed, paused);
    step.reborrow()
        .map_unchanged(|step| &mut step.reports_paused)
        .set_if_neq(stopped || cut.is_some());
    step.map_unchanged(|step| &mut step.substeps).set_if_neq(substeps);
}
