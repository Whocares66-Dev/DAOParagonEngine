//! The world: a level's rooms, an area and what is placed in it, room visibility, doors and placeables, using the
//! world, area transitions and the load's threads.

pub mod area;
pub mod doors;
pub mod interact;
pub mod level;
pub mod pool;
pub mod room_anim;
pub mod rooms;
pub mod transition;

use bevy::prelude::*;

/// Area transitions, triggers/interaction, doors, room visibility, and room animations.
pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<level::pending::PendingAssets>()
            .add_systems(PreStartup, level::pictures::configure_texture_cache_budget)
            .add_systems(
                Update,
                level::pending::poll_pending_assets.before(crate::frame::InterfaceUpdateSet),
            )
            .add_plugins(transition::TransitionPlugin);
        interact::register(app);
        doors::register(app);
        rooms::register(app);
        room_anim::register(app);
    }
}
