//! The placeable's requirements (scratch-tools pages/placeables.md, the placeable's half: what a door, a chest, a lever
//! or a body bag does as the exe has it, GOG 1.05), each the description of the one test that checks it, a file a
//! mechanism under `contract_tests/`: its state change, its actions and use, its fields and getters, its health, its
//! container, its placing and frame update, the points it offers, its walk patch, its trap and its door. A test reaches
//! the game through the area's shared helpers ([`super::contract_support`]): a script command run as a script runs it,
//! a rule called on the call into the game it gives, the install a requirement names; and reads what a script, the
//! pointer, the walk grid, the host or a save is given.
//!
//! Each requirement is in the crate's form ([contract tests](crate#contract-tests)).
//!
//! # Components
//!
//! A sentence's subject is one of these, the module that holds the rule as the exe names it:
//!
//! - the placeable: `CCPlaceable` (world/objects/placeable.rs, placeables.rs, walk_patch.rs): its state and state
//!   change, its labels, its fields, health, container, body bag, model's arrival, placing, frame update, turn, points,
//!   height and walk patch;
//! - the state table: `PlaceableStateTable` (0x00A3BBB0): a row's actions and results, a transition's animation;
//! - the door: `CCPlaceable`'s door functions (world/objects/door.rs, world/doors.rs: `DoorBlocks` 0x0074BCC0,
//!   `UpdateDoorCollision` 0x0074E850, `SetCollisionBlocking` 0x0074D350);
//! - the trap: game/traps.rs (`RaiseTrapTriggeredEvent` 0x0074F900, `RaisePlaceableCollisionEvent` 0x0074DAA0);
//! - the script command: the placeable commands' own pops and pushes (`ScriptCommand`).
//!
//! # Lodged here
//!
//! Until their own areas' rollouts: the use (`CSSubActionHandler::UseObject` 0x007A78F0, game/carry_out.rs, the
//! commands'); the creature's `CanPerformPlaceableAction` (0x006A8860, the creature's); the projectile manager's hold
//! of a placeable's loaded projectile (`CProjectile::Update` 0x007E9630, combat's).
//!
//! # Lodged elsewhere
//!
//! The triggers (`CCTrigger`: their outline, `ContainsPoint` 0x00799130, and their side of a creature's region list)
//! are in combat's ground contract (game/combat/ground_contract_tests/aoe/regions.rs) and world/interact.rs, shared
//! with the area effect; the waypoints' map pins are the map's (gui/panels/map.rs).

use super::contract_support::*;

mod actions;
mod container;
mod door;
mod fields;
mod health;
mod place;
mod points;
mod state;
mod trap;
mod walk_patch;
