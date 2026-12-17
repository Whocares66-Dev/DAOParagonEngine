//! The walk: each creature the player can see moved by its movement controller a frame, its clips played and its place
//! and facing taken from the update into the rules' place, which its drawing follows.
//!
//! Core's `MovementController::update` (crates/core/src/ai/movement/frame_update.rs) decides the frame: the step, which
//! start, stop or turn clip begins or ends, the ends of a stop and a standing turn, the anim input. This system gathers
//! what it needs from the scene (the creature's place and facing, the ground under it, its pace, whether it is drawn,
//! the way to its move target), answers its movement animation ([`animation::WalkerAnimation`]: the clips found in the creature's
//! trees, played on its animation player and clip set, carried by its root motion), then applies the answer: the facing
//! to the creature or its root motion, the capsule's step to its place, the camera's trail, the world's list of movers.
mod animation;
mod frame;
mod placement;

pub use animation::step_move_weights;
pub(super) use frame::*;
pub(crate) use placement::{StepInput, step_and_snap, write_place};

use crate::movement::walk::grid_overlay::Route;

use crate::vector::ToCore;
use crate::world::level::Walker;
use bevy::prelude::*;

/// A route found at the start (PARAGON_ROUTE) is the creature's to walk, where there is one.
pub(super) fn route_to_walker(route: Res<Route>, mut walkers: Query<&mut Walker, With<crate::world::level::Player>>) {
    if route.path.len() < 2 {
        return;
    }
    if let Ok(mut walker) = walkers.single_mut() {
        walker.path.clear();
        walker.path.extend(route.path.iter().copied().map(ToCore::core));
        walker.next = 1;
        walker.set_moving(false);
    }
}
