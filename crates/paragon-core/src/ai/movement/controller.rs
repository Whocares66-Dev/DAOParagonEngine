//! A creature's character controller (#72): the capsule the engine walks each creature by, what it asks of each frame's
//! move, and what the move leaves.
//!
//! **What DAOrigins.exe asks of it** \[C\]: the capsule is made by `CCCreature::CreatePhysicsController` 0x006B1ED0
//! through `Physics::PhysicsScene::CreateController` 0x00821B40 (slope limit 0.5000017, skin 0.1 m, step 0.5 m, z up,
//! constrained climbing; other creatures met while their interaction is on, [`obstacles`]), and moved each frame by
//! 0x006B6880 ([`displacement`], then the controller's move); 0x006B2220 reads its place back into the creature.
//!
//! Here too what decides whether it is met: the interaction count and flag (`ApplyControllerInteraction` 0x0069EB60 and
//! its callers), the collision turned off and on by the death and flight clips' events, the plain placement of a
//! creature without its capsule, and the move of one with no controller ([`no_capsule_move`]).
//!
//! `CreateController` only copies the caller's descriptor into PhysX's: the place widened to doubles, the up axis (2,
//! z), the slope limit, skin and step ([`SLOPE_LIMIT`], [`SKIN`], [`STEP_OFFSET`]), the capsule's radius and height,
//! with the descriptor's own constrained climbing (1 at 0x00821DCA) left as made. Paragon's native side makes the
//! capsule so (native/physx_queries.cpp `Controller`: z up, constrained) and takes the three values with each move
//! (ground.rs `controller_step`). Not ported: the box controller (kind 1, 0x00821BC9) and the null for any other kind
//! (0x00821BAE), since the one caller, 0x006B1ED0, passes a capsule descriptor (vtable 0x00B0F418 at 0x006B20A5); the
//! scene's lock, the hit report and the wrapper object, which are the exe's threads and object model.
//!
//! The move itself is the exe's PhysX 2.8 `NxController::move`, whose counterpart is PhysX 5's `PxController::move`
//! (native/physx_queries.cpp, the app's movement/ground.rs `controller_step`; dev/PHYSX.md). Where the game's PhysX
//! behaves otherwise than PhysX 5 is recorded in DAOLib dev/PATHFINDING.md, "The controller's descriptor and its move".

mod interaction;
mod placement;
mod sweep;

#[cfg(test)]
mod tests;

pub use interaction::{
    apply_capsule_interaction, apply_controller_interaction, capsule_included, controller_included,
    disable_controller_collision, enable_controller_collision, interaction_count, refresh_controller_interaction,
    set_capsule_interaction_count, set_controller_interaction_count,
};
pub use placement::{no_capsule_move, plain_placed, walk_without_capsule};
pub use sweep::{
    FALL, Flags, MIN_DIST, MOVE_MASK, OBSTACLE_REACH, SKIN, SLOPE_LIMIT, STEP_OFFSET, Slide, Stepped, displacement,
    obstacles, retry_step_offset, start_height,
};
