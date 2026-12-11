//! Movement: the walk grid and its search, path smoothing, the creatures' stamps, collision and the character
//! controller, walking, the player's steering and the party's following.

pub mod command_end;
pub mod creature_stamps;
pub mod follow;
pub mod ground;
pub mod steer;
pub mod transition;
pub mod walk;
pub mod walkgrid;

use bevy::prelude::*;

/// Creature locomotion and party follow.
pub struct MovementPlugin;

impl Plugin for MovementPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(walk::WalkPlugin);
        follow::register(app);
    }
}
