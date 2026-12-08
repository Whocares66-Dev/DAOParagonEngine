//! The physics scene clock and its Bevy integration.

use bevy::prelude::*;

/// The physics scene's clock this frame (core's [`paragon_core::physics::physics_scene::SceneClock`]): the substeps of
/// [`paragon_core::physics::physics_scene::MAX_TIMESTEP`] the scene takes, which its cloth, its physics particles and
/// its trigger reports advance by.
#[derive(Resource, Default)]
pub struct PhysicsStep {
    clock: paragon_core::physics::physics_scene::SceneClock,
    /// The substeps taken this frame.
    pub substeps: u32,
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

/// `PhysicsScene::Simulate` (0x0082CCC0) once a frame, before what it steps: the frame's time handed to the scene's
/// clock, none while the world's clocks stand (`SetWorldClocksStopped` 0x005D5540 pauses the scene, 0x00821030). The
/// time is the frame's (`Time`), where the exe's physics timer (`PhysicsManager::GetTimer`, updated by
/// `PhysicsWorld::BeginUpdate` 0x008370C0) reads real time: the two part only where the frame's is capped (at 0.1 s
/// here, 1 s in `Simulate`), which changes the fraction carried and not the one substep taken. Exclusive: the clocks'
/// state is the rules' world's.
fn simulate_physics(world: &mut World) {
    let elapsed = world.get_resource::<Time>().map_or(0.0, Time::delta_secs);
    let stopped =
        crate::scripting::rules::has_rules(world) && crate::scripting::rules::rules(world).world_clocks_stopped();
    let mut step = world.resource_mut::<PhysicsStep>();
    let substeps = step.bypass_change_detection().clock.simulate(elapsed, stopped);
    step.map_unchanged(|step| &mut step.substeps).set_if_neq(substeps);
}
