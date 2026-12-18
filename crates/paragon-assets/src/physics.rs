//! A model's physics shapes (parsed in pure Rust via `paragon_formats::collision::shapes_of` over its `.phy`): what
//! an effect's emitters are born on.

mod groups_mask;
mod shapes;

pub use groups_mask::{groups_mask_of, physics_object_get_groups_mask};
pub use shapes::{PhysicsShape, ShapeKind, physics_shapes};

#[cfg(test)]
mod tests;
