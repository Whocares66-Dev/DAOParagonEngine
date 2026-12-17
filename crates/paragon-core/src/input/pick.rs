//! The cursor's pick (`GameModeExplore`'s 0x0070EAA0 over `World::Raycast`'s classified hits, 0x00648B70; DAOLib
//! dev/GUI.md, "The cursor's pick"): what a hit is by its shape's groups, and which of the ray's hits is taken. The app
//! casts the ray, names each shape's owner and judges each object met.

mod creature;
mod cursor;
mod raycast;
mod selection;

pub use creature::{creature_verdict, object_verdict};
pub use cursor::{update_cursor, update_highlighted_object};
pub use raycast::{Hit, Met, NONWALKABLE, RecordKinds, SELECTION, classify, raycast};
pub use selection::{Picked, Verdict, pick};

#[cfg(test)]
mod ray_tests;
