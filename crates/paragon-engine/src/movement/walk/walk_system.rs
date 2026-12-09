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
pub(crate) use placement::{CapsuleStep, controller_move, leave, leave_object, write_place};

use crate::movement::walk::grid_overlay::Route;

use crate::vector::ToCore;
use crate::world::level::Walker;
use bevy::prelude::*;

/// Whether a clip event of the creature drawn as `entity` reaches its walker's anim controller
/// (`MovementController::OnAnimEvent` 0x00A631F0, [`paragon_core::ai::movement::on_anim_event`]): a creature not drawn
/// drops it, and so does a drawing with no walker or no creature.
pub(super) fn reaches_walker(world: &World, entity: Entity) -> bool {
    world.get::<Walker>(entity).is_some()
        && crate::scripting::objects::drawn_id(world, entity).is_some_and(|object| {
            paragon_core::world::objects::scene::controller_drawn(paragon_core::world::World::from_ecs(world), object)
        })
}

/// A route found at the start (PARAGON_ROUTE) is the creature's to walk, where there is one.
pub(super) fn route_to_walker(route: Res<Route>, mut walkers: Query<&mut Walker, With<crate::world::level::Player>>) {
    if route.path.len() < 2 {
        return;
    }
    if let Ok(mut walker) = walkers.single_mut() {
        walker.path.clear();
        walker.path.extend(route.path.iter().copied().map(ToCore::core));
        walker.next = 1;
    }
}
