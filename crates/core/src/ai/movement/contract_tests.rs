//! The mover's requirements (scratch-tools pages/movement.md: how a creature gets where it is sent, as the exe has it,
//! GOG 1.05), each the description of the one test that checks it, a file a mechanism under `contract_tests/`. A test
//! reaches the game through the area's one helper file ([`crate::ai::pathfinding::contract_support`]): a controller
//! stepped one update, a rule called on the game it gives, a grid made as the host hands one over; and reads what a
//! script, the host, the walk grid or a save is given. The walk grid's own requirements are
//! [`crate::ai::pathfinding`]'s (its `contract_tests`).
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
//! - the movement controller: `MovementController` (ai/movement.rs, ai/movement/movement_controller.rs, speed.rs,
//!   path_follow.rs, frame_step.rs, frame_update.rs, undrawn_step.rs): its state, speed, path following, turn, stop,
//!   move target and one update;
//! - the creature's movement: `CCCreature`'s movement methods (ai/movement/controller.rs, world/placement.rs,
//!   world/objects/scene.rs: `UpdateController` 0x006B6880, `SnapToGround` 0x006B1790, `ReleaseAnimController`
//!   0x00A630C0, `PlaceObstacle` 0x006A3BC0 and the stamp it places);
//! - the move update: `CSSubActionHandler::MoveUpdate` 0x007A9130 (ai/move_update.rs);
//! - the in-the-way handler: `HandleCreaturesInTheWay` 0x007A3810, `ReactToCreatureInTheWay` 0x007A3A20 and
//!   `CCArea::CreaturesInTheWay` 0x0073F230 (ai/in_way.rs);
//! - the multi-place walk: `CSSubActionHandler::MoveToMultiLocations` 0x007A9BD0 (ai/multi_move.rs);
//! - the drive: `CCCreature::SteerDrive` 0x006ADCF0 and `CSSubActionHandler::Drive` 0x007A8C20 (ai/drive.rs);
//! - the steering: `PlayerSteering` 0x00763650 (ai/drive/steering.rs).
//!
//! # Lodged here
//!
//! The world F2's movement tests left in its files: `ReleaseAnimController` (world/objects/scene.rs) and the snap
//! `SetPosition` ends in (world/placement.rs), now the creature's movement's requirements here.
//!
//! # Lodged elsewhere
//!
//! - The movement's animation controller (`MovementAnimController`, `RootMotion`, the transitions: ai/movement/motion.rs,
//!   root_motion.rs, transition.rs, anim_controller.rs) is animation's, for its rollout.
//! - The capsule's size, `CreatePhysicsController` and the overlap test (world/placement.rs's other tests), and the
//!   capsule's interaction count and collision (`ApplyControllerInteraction` 0x0069EB60 to
//!   `AdjustControllerInteractionCount` 0x006A0E30, ai/movement/controller.rs) are physics and collision's.
//! - The move target's combat side (`IsWithinCombatApproachRange` 0x006A8380 and the strike point it aims at,
//!   ai/strafe.rs) is combat's; the strafe weights there are animation's.
//! - The commands' walks (game/carry_out: `MoveToLocation`, the approaches as the commands run them) are the commands'
//!   (game/commands/contract_tests/walks.rs).
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled. Items are numbered by mechanism: M the mover's, W the walks'.
//!
//! - M1. The last waypoint's stop radius is 0 where the exe's is 0.05 m: `MoveUpdate` 0x007A9130 stores its third
//!   argument, 0.05 from every caller, at 0x007A92E8 into the path's +0x90, which `AdvanceAlongPath` 0x00A64128 reads;
//!   the frame's step passes 0.0 (ai/movement/frame_step.rs, the `FollowPathInput` it builds). A walker inside 5 cm of
//!   its last waypoint is put on it and arrives that update in the exe, a frame or more later here. The follower's own
//!   rule with a radius given is follow.rs's.
//! - M3. A creature hidden in Explore or Combat stays on the client master's list until its fade-out ends (0x00695A90)
//!   with its drawn byte already 0, so a walking one would be stepped by both the client pass and its sub-action in a
//!   frame (`UpdateMovement` 0x006BB890 and `MoveUpdate` 0x007A9130 at 0x007A950A): read from the code, not run, not yet
//!   decided whether a player or a script can tell; on the running-game list.
//! - W1. A path whose start the fan search replaced is walked from waypoint 1: the exe marks the path as starting away
//!   from the creature (`MovementPath+8`, `RequestPath` 0x0073EA80) so the follower walks to waypoint 0 first;
//!   `request_ends` (ai/pathfinding/request_path.rs) replaces the start with no mark and every walk begins at next 1
//!   (move_update.rs, multi_move.rs), so the creature heads from its blocked spot straight for waypoint 1.
//! - W2. The stamps lifted about a request are written back as they were (`WalkGrid::with_lifted`, the request's
//!   put-back), where the exe places them anew from the state at that moment (`PlaceObstacle` 0x006A3BC0 at 0x0073EF7B):
//!   a stamp left soft by a cancelled walk turns hard there in the exe and stays soft here. The requirement test
//!   `walk::open_item_w2_the_movers_and_its_targets_stamps_are_put_back_as_they_were` states Paragon's side.
//! - W3. A creature's stamp is placed by the host's once-a-frame sync (`creature_stamps::StampSync::sync`,
//!   ai/movement/creature_stamps.rs, run after the world's pass) from what changed, not inside the call that moves or stops it
//!   (`OnPositionChanged` 0x006B5EF0; `StopMovement` 0x006A9430 calls `PlaceObstacle` 0x006A3BC0 at 0x006A9455): within
//!   a frame the grid can be a change behind the exe's. A stop's stamp is asked of the host (`obstacle_due`), as the
//!   controller is the app's (`Walker`) and the rule cannot reach the grid; stop.rs's sentences say "a stamp asked",
//!   Paragon's side, carried by `a_stop_asked_takes_a_walker_to_its_stop_and_a_turn_to_idle`,
//!   `a_stop_with_none_asked_clears_the_path_and_keeps_the_state`, `the_keys_stop_takes_a_walk_or_a_turn_to_its_stop`
//!   and `a_dropped_walk_is_idle_at_once_with_no_stop_and_no_stamp`.

use crate::ai::pathfinding::contract_support::*;

/// `c` shown (`SetVisible` 0x006AA890), at once.
fn show(w: &mut World, c: u32) {
    crate::world::objects::scene::set_visible(&mut crate::scripting::delivery::functions(w).game, c, true, 0.0, 0.0);
}

mod drive;
mod facing;
mod follow;
mod ground;
mod in_way;
mod multi;
mod speed;
mod stamp;
mod state;
mod steering;
mod stop;
mod update;
mod walk;
