//! The walk grid's requirements (scratch-tools pages/pathfinding.md: what a request answers for a grid, its stamps, a
//! mover and two points, as the exe has it, GOG 1.05), each the description of the one test that checks it, a file a
//! mechanism under `contract_tests/`. A test reaches the game through the area's one helper file
//! ([`super::contract_support`]): a grid made as the host hands one over, a mover, one request; and reads what a mover,
//! a script or the walker is given. The mover's requirements are [`crate::ai::movement`]'s (its `contract_tests`).
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table. A test that states Paragon's own side of an item of the open list begins "Open item N:". A sentence
//! that states what nothing outside the area can observe begins its evidence bracket with `internal;`.
//!
//! # Components
//!
//! A sentence's subject is one of these, the module that holds the rule as the exe names it:
//!
//! - the walk grid: `Pathfinding::Grid` and `Pathfinding::World`'s cell tests and stamps (grid.rs, is_free.rs,
//!   patch_stamp.rs, area_effect_marks.rs, area_grids.rs, stopwatch.rs, ai/grid_cell.rs);
//! - the map abstraction: `Pathfinding::MapAbstraction` (map_abstraction.rs);
//! - the search environment: `Pathfinding::SearchEnvironment`'s three variants (search_environment.rs);
//! - the pathfinder: `Pathfinding::Pathfinder`, its searches, its driver and its smoothing (pathfinder.rs,
//!   ai/movement/walksmooth.rs, ai/movement/path_search.rs);
//! - the path request: `CCObject::RequestPath` 0x0073EA80 (request_path.rs);
//! - the area: `CCArea`'s placement searches (placement.rs; world/placement.rs's probe and line test);
//! - the placeable: `CCPlaceable`'s patch and use-spot methods on the grid (placeable_patch.rs).
//!
//! # Lodged elsewhere
//!
//! The script commands `IsLocationSafe` and `GetSafeLocation` (0x0065AF40, 0x0065B0D0) are asked where the commands
//! are (scripting/commands/world/locations.rs). Who asks for a path, when, with which stamps lifted, and what is done
//! with the answer is the mover's ([`crate::ai::movement`]) and the commands'.
//!
//! # The smoothing
//!
//! The smoothing's requirements (ai/movement/walksmooth.rs, `Smoother`: Smooth 0x00A4C790, Collapse 0x00A4C2A0, the
//! corner pass 0x00A4C930, the driver's choice 0x00A4E1B0) are in that module's test module, as they set the
//! smoother's private window (W.30 to W.44): 37, of which 22 are marked internal (the measures, the window's marks
//! and the driver's choice of a leg or a pass, by which the exe's own arithmetic is matched call by call); the other
//! 15 ask what a path's points become.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled. Items are numbered G, the grid's and searches'.
//!
//! - G1. A request whose start is within 0.01 m of its goal answers a path of one point (request_path.rs, `request`'s
//!   doc), Paragon's own rule for the sub-actions' callers; the exe's straight walk (0x0073ED99-0x0073EDDB) answers the
//!   two ends. No requirement asks it.
//! - G2. `NearestFree` and `GetSafeLocation` are core's whole (`WalkGrid::nearest_free`, `WalkGrid::get_safe_location`);
//!   the app gives them its physics scene alone (paragon/src/movement/walk/safe_location.rs `safe_spot`).
//! - G3. `MapAbstractionBuilder` is not ported (its ledger rows not-needed): a layout without its baked coarse levels
//!   gets none here, where the exe builds them.

use super::contract_support::*;

/// A door's cell kind (a shut door's patch), which bars a leg and blocks an end.
const DOOR: u8 = 7;
/// A wall's cell kind: no step onto it.
const WALL: u8 = 8;
/// The cell kind off the walkable ground: no step out of it either.
const OUTSIDE: u8 = 9;
/// The kind the walk grid answers for a cell off it (0x00A49070).
const OFF_THE_GRID: u8 = 9;
/// An ordinary creature's stamp kind.
const STANDING: u8 = 6;
/// A ghost's stamp kind.
const GHOST: u8 = 5;
/// The kind a lifted patch leaves.
const OPENED: u8 = 1;

/// The ring counter's lowest bit in a cell's byte (bits 6 and 7).
const RING_ONE: u8 = 0x40;
/// A triangle wound as a melee ring's places are (centre, vertex, next vertex clockwise from +Y) holding cell (0, 0)'s
/// middle (0.25, 0.25) on the test grids.
const CLOCKWISE: [Vec2; 3] = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0)];

mod abstraction;
mod cells;
mod ends;
mod legs;
mod open_list;
mod patches;
mod placement;
mod planning;
mod probes;
mod request;
mod search;
mod steps;
mod straight;
mod use_spots;
