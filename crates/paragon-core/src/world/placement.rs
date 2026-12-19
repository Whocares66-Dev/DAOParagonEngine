//! The snap SetPosition ends in (`CCCreature::SetPosition` 0x006B5EF0 calls 0x006B1790 unless the game mode is 9,
//! loading; DAOLib dev/PATHFINDING.md and dev/COLLISION.md section 5, #233, 64955be, issue #144): the creature's body
//! is put at the ground's z, and where its capsule would overlap a shape there, at the nearest safe place instead.
//!
//! - **The overlap test** (0x006B1600 over `PhysicsScene::OverlapCapsule` 0x0082EC20, mask 0x02011134) \[C\]: a
//!   vertical capsule from (x, y, c - h/2) to (x, y, c + h/2), c the feet's z plus the creature's +0x784, its radius
//!   the controller's (+0x64) and h its height (+0x6C); true when any shape the mask meets overlaps it. The mask has
//!   the creatures' controllers' bit (0x10); the mover's own is excluded by id (below). False with no controller or no
//!   area.
//! - **The search** \[C\]: on an overlap, GetSafeLocation (0x0073E370, 10 m, snapped to the ground; at 0x006B18E0), for
//!   a moving creature NearestFree (0x0073E7F0; at 0x006B18A9). With no overlap only the ground z is taken.
//! - **The capsule's size** (0x006B1ED0, PATHFINDING.md:523-528) \[C\]: h = min(the creature's height, 1.7) (slot 0x1B0
//!   through 0x0069EE10: apr_base Height), r = apr_base PerSpace; a member of the active party (the "big kind"
//!   0x006A2CE0 is IsFollower 0x00631830 == 1 on the party's +0x234 map) has the floors h >= 1.426 and r >= 0.35
//!   (0x00B0F280, 0x00B0F284). With s = 0.6 r: cr = max(s, 0.1) (+0x77C, 0x006B2024..0x006B207A), ch = max(h - 2 s -
//!   0.2, cr + 0.1) (+0x780), the centre above the feet s + ch/2 + 0.1 (+0x784, 0x006B20B7). The controller's radius is
//!   cr and its height ch.
//! - **The mover is excluded by id** \[C\] (PATHFINDING.md:361, COLLISION.md section 5 :247, :263, :291): 0x006B1600
//!   pushes the creature's own id (0x006F1340, 0x006B16AF..0x006B16C8) into the exclusion list given to OverlapCapsule,
//!   whose report (0x00827690, callback 0x008276B0) skips any shape whose GetActorObjectId (0x0081C970) is in it. The
//!   mover's own controller never counts, wherever it still stands; only other creatures' controllers (0x10), static
//!   shapes and placeables do. A short move onto free ground runs no search.
//!
//! - **IsLocationSafe** \[C\] (PATHFINDING.md :61, 266466d): the grid's IsFree and one diagonal ray from pos + (-s, -s,
//!   0) to pos + (s, s, 2 s) (:409, mask 0x02011134, s = max(0.6 PerSpace, 0.1)); with creatureCheck also 0x0073D780, a
//!   2-D segment against creatures' discs (:415). The snap passes creatureCheck 0 (:423); the script SetPosition's 5 m
//!   search (safe flag, 0x006554B0, :808) passes 1, so `safe_probe(object, true)` there. Their `mc` is creature+0xA40,
//!   not +0xA30.
//! - **The search's kind** \[C\] (PATHFINDING.md:953): NearestFree for a creature whose movement controller is "moving"
//!   (0x00A630E0: not bound by a scene or conversation, and its movement state +0xF0 not 0, walking, running, stopping,
//!   turning in place, or its drawn figure's movement tree not yet faded), else GetSafeLocation. `World::moving` is
//!   kept by walk.rs; `World::movement_enabled` is the bind.
//!
//! NearestFree's direction is minus the creature's normalised movement direction (0x006B1850, `position::toward`).
//! INFERRED here: the level's statics are asked through the host ([`crate::world::game::Data::capsule_overlaps`]); the
//! other creatures' controllers are tested as capsules of the same size at their positions (dead ones not: a corpse's
//! controller is taken as gone).

mod controller;
mod position;
mod safety;

pub use controller::{
    Controller, ControllerState, EXTENTS_AS_MADE, EXTENTS_MASK, LEAST_RADIUS, Placed, controller_of, controller_stands,
    controller_wanted, get_controller_height, grow_controller_extents, has_controller, point_segment_dist_sq,
    ray_capsule, update_controller_extents,
};
pub use position::{
    Landing, NEAREST_FREE_REACH, SNAP_REACH, put_with_snap, snap_ground, snap_placement, snap_placement_forced,
};
pub(crate) use position::{apply_snap, set_position, set_undrawn_position, should_snap_controller};
pub use safety::{
    Disc, PlacementScene, RAY_LIFT, SafeProbe, SafeSearch, WorldScene, capsule_overlaps, placement_overlaps,
    safe_probe, safe_probe_at, segment_clear_except_mover, segment_clear_of_creatures,
};
pub(crate) use safety::{movement_radius, safe_probe_in};

/// What `CCArea::IsSegmentClearOfCreatures` (0x0073D780) adds to the mover's radius: the double 0.01 at 0x00AE7FF0
/// (0x0073D819), the sum stored as a float (0x0073D82A).
pub(crate) const MOVER_MARGIN: f32 = 0.01;

#[cfg(test)]
mod controller_tests;
#[cfg(test)]
mod overlap_tests;
#[cfg(test)]
mod position_tests;
