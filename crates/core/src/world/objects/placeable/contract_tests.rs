//! The placeable's requirements (scratch-tools pages/placeables.md, the placeable's half: what a door, a chest, a lever or
//! a body bag does as the exe has it, GOG 1.05), each the description of the one test that checks it, a file a mechanism
//! under `contract_tests/`: its state change, its actions and use, its fields and getters, its health, its container,
//! its placing and frame update, the points it offers, its walk patch, its trap and its door. A test reaches the game
//! through the area's one helper file ([`super::contract_support`]): a script command run as a script runs it, a rule
//! called on the call into the game it gives, the install a requirement names; and reads what a script, the pointer, the
//! walk grid, the host or a save is given.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table. A test that states Paragon's own side of an item of the open list begins "Open item N:".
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
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! 1. The physics report's trap branch has no sender: `CPhysicsTriggerReport::OnTrigger` (0x007E96B0) raises
//!    TRAP_TRIGGERED when a controller's shape (mask 0x10) enters a placeable's (mask 4); `raise_trap_triggered_event`
//!    (game/traps.rs) ports the raise and nothing calls it, which shapes carry the two masks being the physics page's.
//!    The raise itself is a requirement (trap.rs); a placeable walked into springs nothing here.
//! 2. The door's moving word (+0x6B0, stored at 0x0074FA06 in every state change of a door, cleared by animation event
//!    13) is not kept, and the report's leave branch (0x007E97A7: a controller leaving a still door runs
//!    `CCCreature::OnPositionChanged` 0x006B5EF0 with its flag set) is missing.
//! 3. A door's collision is derived from "active and BlockVis" whenever the shapes are asked (`shapes_of`,
//!    world/objects/placeables.rs), where the exe writes the physics mask only at a state change, the model's entry to
//!    the scene and a scene's edges (`UpdateDoorCollision` 0x0074E850), so after `SetActive` the two can differ until
//!    the next of them; an inactive placeable's shapes being out of the scene was seen in the game (#242), how is
//!    `CCObject::SetActive`'s to read. `health.rs`'s open item 3 test states Paragon's side.
//! 4. PLACEABLE_COLLISION is raised from a per-frame overlap test with a baseline sample (`PlaceableCollisions`,
//!    game/traps.rs, marked inferred) standing for the physics report's enter (0x007E96B0) and the once-a-frame byte
//!    (+0x6CD, cleared in `AIUpdate` 0x0074D8C0). `trap.rs`'s open item 4 test states Paragon's side.
//! 5. The state change writes the interactive byte directly (world/objects/placeable.rs) where the exe calls
//!    `CCObject::SetObjectInteractive(0)` (0x0069BA70), which also ends the interactive marker; the requirements read
//!    the byte only.
//! 6. The state table is read by column name through the host's data (`placeable_row`), where the exe finds the action
//!    groups by position against BlockVis (0x00A3BBB0); the same for every shipped table.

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
