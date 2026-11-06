//! Movement's rules as plain data (issue #392): what the exe's movement controller, move update and root motion decide, with
//! positions as arrays (x, y, z in the game's own space, z up) and no engine, physics or clock in them. The app crate
//! (`paragon`, movement/walk.rs, scripting/approach.rs, creature/root_motion.rs) reads its components, calls these and writes
//! the answer back; what comes from PhysX or the walk grid (a sweep's hit, a path) comes in as values it fills.

use crate::vm::functions::Functions;
use crate::world::ObjectType;
use std::collections::HashMap;

/// How fast a mover's speed eases toward the speed it wants, metres a second a second (0x00A635D0:
/// the frame's milliseconds times 0.001 times 8, up or down).
pub const ACCELERATION: f32 = 8.0;

/// A mover's speed after a frame of `dt` seconds (`UpdateSpeed` 0x00A635D0): toward the speed it wants by at most
/// [`ACCELERATION`] x `dt`, never past it. The set-off of a run with no start clip (a fight, or a row with no node) is this
/// alone: 0 to a human's run speed in about 0.44 s; a start clip's, which the rule below skips, is its root motion's.
pub fn eased_speed(speed: f32, pace: f32, dt: f32) -> f32 {
    let change = ACCELERATION * dt;
    speed + (pace - speed).clamp(-change, change)
}

/// The rate every leaf of the movement tree plays at for a speed (animmove, 0xA6AA70): below the walk
/// speed over what the walk cycle covers, between the walk and run speeds a line from walk speed over
/// walk cover to run speed over run cover, above the run speed over what the run covers. Each pair
/// is a speed and the speed its cycle was authored at.
pub fn move_rate(speed: f32, walk: (f32, f32), run: (f32, f32)) -> f32 {
    let ((game_walk, anim_walk), (game_run, anim_run)) = (walk, run);
    let (kw, kr) = (game_walk / anim_walk.max(0.01), game_run / anim_run.max(0.01));
    let span = game_run - game_walk;
    if span.abs() <= 1e-6 || speed > game_run - 1e-6 {
        speed / anim_run.max(0.01)
    } else if speed < game_walk - 1e-6 {
        speed / anim_walk.max(0.01)
    } else {
        kw + (kr - kw) * (speed - game_walk) / span
    }
}

/// `MovementController::StepPosition` (0x00A63D50): the frame's target along the desired direction by `StepLength` (0x00A63100,
/// the speed times the frame's seconds), times the corner factor (1: see the call).
pub fn step_position(here: [f32; 2], direction: [f32; 2], speed: f32, dt: f32) -> [f32; 2] {
    let step = speed * dt;
    [here[0] + direction[0] * step, here[1] + direction[1] * step]
}

/// The path follower's frame (#291; `MovementController::AdvanceAlongPath` 0x00A63F40, from `FollowPath` 0x00A64350, which
/// `MoveUpdate` 0x007A9130 calls with the creature's position before `SetPosition` moves it there by its controller): from
/// `here`, with `way` to the next waypoint and `step` the frame's distance, the frame's target and whether the waypoint is
/// passed. A waypoint no farther than the step is the target and is passed at once (`AdvanceWaypoint` 0x00A63E10),
/// whatever the controller then does with the step; otherwise the target is the step along the way. So a waypoint the
/// controller holds a few centimetres short of (a wall's skin at a corner) is left behind and the next frame aims at the
/// one after, along which the controller slides on.
/// Not ported: the stop distance on the last waypoint (path +0x90) and the facing aimed past a waypoint within 0.5 m.
pub fn follow(here: [f32; 2], way: [f32; 2], step: f32) -> ([f32; 2], bool) {
    let length = way[0].hypot(way[1]);
    if length <= step {
        ([here[0] + way[0], here[1] + way[1]], true)
    } else {
        // `normalize_or_zero`: a step of 0 or less along a way longer than it is never a division by zero here, since
        // `length > step >= 0` only fails to be positive for a NaN.
        let k = if length > 0.0 { step / length } else { 0.0 };
        ([here[0] + way[0] * k, here[1] + way[1] * k], false)
    }
}

/// `MovementController::CornerFactor` (0x00A63450, from `FollowPath` 0x00A64350; the name misleads: it reads the ground's
/// slope): the share of a step a run out of combat takes, `d = -dot(ground normal, facing) * 0.65` (0.65, double 0x00B596D8),
/// none cut where `d` is not above 0 (level ground, or downhill), else `max(0, 1 - d)`. The normal is the creature's cached
/// ground (`RefreshGroundCache` 0x006954C0, +0x1B0, which the controller's input holds at +0x20), the facing its forward vector
/// (+0x130, the input's +0x10): running straight up a slope of 30 degrees takes 0.675 of the step.
pub fn slope_factor(normal: [f32; 3], facing: [f32; 3]) -> f32 {
    let length = facing.iter().map(|x| x * x).sum::<f32>().sqrt();
    let dot = if length > 0.0 {
        (0..3).map(|k| normal[k] * facing[k] / length).sum::<f32>()
    } else {
        0.0
    };
    let d = -dot * 0.65;
    if d > 0.0 { (1.0 - d).max(0.0) } else { 1.0 }
}

/// Whether two physics actors may collide (`Physics::PhysicsActorPairFiltering::onActorPairs`, 0x00821A40, the game's
/// `NxUserActorPairFiltering`): `group_a` and `group_b` are the actors' group ids (vtable +0x58). A pair collides when one is
/// in the table {4, 1, 6} (0x00B270E8: 4 the creatures' controllers, COLLISION.md; 1 and 6 not identified, INFERRED) and
/// neither is in group 3; every other pair gets the filtered byte set. Controller against controller is not this test
/// but the interaction count's ([`obstacles`], `Controller::move` of nxcharacter.dll), so Paragon's creature-versus-creature
/// bump does not call it: in PhysX 5 (the engine Paragon's controller scene runs on, `PxControllerManager`) the rule would be
/// the simulation filter shader's `PxFilterFlag::eSUPPRESS` on a pair, and Paragon's scene simulates nothing (no dynamic
/// actors), so there is no pair to filter.
pub fn actors_collide(group_a: i16, group_b: i16) -> bool {
    const TABLE: [i16; 3] = [4, 1, 6];
    TABLE.iter().any(|&g| group_a == g || group_b == g) && group_a != 3 && group_b != 3
}

/// What the move update's search block (`if (bVar9)`, 0x007A9240) does on an update that searches: `chosen` is flag 3 (the
/// goal chosen this update), `repath` state 2. With either the block runs whether or not a search is under way (flag 4): a
/// new search from call 1 (`MovementPath::Free` 0x00A625B0, `Reset` 0x00A62890), the walker stopped
/// (`CCCreature::StopMovement(!flag 0)` 0x006A9430) and, with `s_reactToBlockersInCombat` (1), the 200 ms settling filed
/// (0x007A92A1); the standing count restarts (`int 1 = 0; flag 8 = 1`) unless the state is 2 (0x007A924C). A search under
/// way asked again without either (flag 4), or one made by the path's end alone, only cancels the path
/// (`MovementPath::Cancel` 0x00A62960) and does neither.
#[derive(Debug, PartialEq, Eq)]
pub struct SearchBlock {
    /// A new search from call 1, with the stop and the settling.
    pub settles: bool,
    pub restarts: bool,
}

pub fn search_block(chosen: bool, repath: bool) -> SearchBlock {
    let runs = chosen || repath;
    SearchBlock {
        settles: runs,
        restarts: runs && !repath,
    }
}

/// One update's lerp of a place toward its target (`RootMotion::Update` 0x00A65ED0): while the time is before the end, the
/// share of what is left that this step's `ms` is of the time left, at most 1.
pub fn lerp_toward(from: [f32; 3], target: [f32; 3], ms: i32, time_ms: i32, end_ms: i32) -> [f32; 3] {
    if time_ms >= end_ms {
        return from;
    }
    let share = (ms as f32 / (end_ms - time_ms) as f32).min(1.0);
    [0, 1, 2].map(|k| from[k] + (target[k] - from[k]) * share)
}

/// The same for the yaw (radians): the shortest turn to the target (`Quaternion::Yaw` of target x conjugate) by the share.
pub fn lerp_yaw(from: f32, target: f32, ms: i32, time_ms: i32, end_ms: i32) -> f32 {
    if time_ms >= end_ms {
        return from;
    }
    let share = (ms as f32 / (end_ms - time_ms) as f32).min(1.0);
    let delta = (target - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    if delta.abs() < 1e-6 { from } else { from + delta * share }
}

/// `CCObject::SetPosition` without the controller (0x006A3150's `+0x420` set branch): the root motion's x and y at the ground's z,
/// whatever z the clip's translation gives (the new z is the ground under the place before the step).
pub fn plain_placement(place: [f32; 3], ground_z: f32) -> [f32; 3] {
    [place[0], place[1], ground_z]
}

/// The state key of a creature's controller interaction count (sub-action 53, `SetControllerInteractionCount` 0x0069EBB0):
/// 0 or less is EXCLUDE, so no other creature's sweep meets it (0x0069EB60: INCLUDE while the count is above 0).
pub const INTERACTION_COUNT: &str = "interaction_count";

/// How far from a step's target another creature can be and still be met by the controller's sweep (its fall is
/// straight down): the most a frame's slide adds (20 m/s for a frame of a tenth of a second), two of the widest capsules
/// (a bronto's 0.9 m) and the skin, with room to spare.
pub const OBSTACLE_REACH: f32 = 6.0;

/// The other creatures' controllers a walker's moves meet (PhysX's `Controller::move` takes every other controller its
/// filter keeps; the game's keeps those whose interaction flag is not EXCLUDE, DAOLib dev/PATHFINDING.md, "The
/// controller's descriptor and its move"): the creatures of its area, at their places this frame, with
/// their capsules. A creature's flag is INCLUDE while its `+0x778` count is above 0 and its `+0x1AC` byte is set
/// (0x0069EB60; the count starts at 1, 0x006BA3A4), else EXCLUDE. INFERRED: `+0x1AC` (CCObject's vfunction 80,
/// 0x0069A950, which also adds the object to its area's physics) is taken as the object being active, and the count's
/// drop to 0 (0x006A0DF0, from an animation event, 0x006C0BF0) as death's; the count's other changes (sub-actions 37 and
/// 51, the CCCreature vfunctions 29 and 30, SetObjectProperty and 0x0069EBB0's other callers; DAOLib dev/PATHFINDING.md,
/// "The controller's descriptor and its move") are not modelled; nor are the two sub-actions that take the count down while
/// they play (`AdjustControllerInteractionCount` 0x006A0E30, read from `PlayAnimation` 0x007A4390 at 0x007A462F/0x007A467E when
/// its flag 5 is set, and from `ExecuteEffect` 0x007AAC10 at 0x007AAFEB, 0x007AB2B7 and 0x007AB7AE for an effect's animation
/// with its flag set: the creature then blocks no other controller until the animation ends). The rule itself, that each
/// controller whose flag is not EXCLUDE is an obstacle of every other's sweep and no other test (no group, no team), is
/// `Controller::move` 0x10005FC0's in nxcharacter.dll (DAOLib dev/PATHFINDING.md), read. The creatures farther than
/// [`OBSTACLE_REACH`] from the step's target are left out: the sweep cannot reach them.
pub fn obstacles(
    f: &Functions,
    object: u32,
    positions: &HashMap<u32, [f32; 3]>,
    toward: [f32; 2],
) -> Vec<([f32; 3], crate::Controller)> {
    let Some(area) = f.world.get(object).map(|o| o.area) else {
        return Vec::new();
    };
    f.world
        .ids()
        .into_iter()
        .filter(|&id| id != object)
        .filter_map(|id| {
            let o = f.world.get(id)?;
            if o.kind != ObjectType::Creature
                || o.area != area
                || !o.active
                || f.world.creature_dead(id)
                // An interaction's sub-action 53 sets the controller count to 0 (SetControllerInteractionCount 0x0069EBB0):
                // EXCLUDE, so no sweep meets it (scripting/interact.rs).
                || o.state.get(INTERACTION_COUNT).is_some_and(|c| *c <= 0)
            {
                return None;
            }
            let feet = positions.get(&id).copied().unwrap_or(o.position);
            ((feet[0] - toward[0]).hypot(feet[1] - toward[1]) <= OBSTACLE_REACH).then(|| (feet, f.controller_of(id)))
        })
        .collect()
}

/// Where the walk and run loops next restart: a clip's event 26 (`MvmtSetOffset`) leaves a frame's phase (`OnAnimEvent`
/// 0x00A6BFA0 case 0x1A: the text's integer over 30, in seconds, replacing any before it), and `StartLeafClips` (0x00A69AD0)
/// restarts the loops at it and forgets it. The run's start clips name where their cycle picks up. The value is in seconds
/// (the tree's `ForwardClipGroup40` 0x00A5F010 starts the loops that far into the clip; `StartLeafClips`' argument is 0 at every
/// site read, so the phase is all there is), and the mode-4 enter (0x00A6B710, [`LeafPhase::clear`]) zeroes it first. Only
/// three vanilla clips carry the event (mh_m.mov_p_l180_rf "34", mov_p_l90_rf "21", mov_p_r90_rf "4"); it does not shift the
/// clip that carries it, only the loops at the next mode-2 enter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LeafPhase(f32);

impl LeafPhase {
    /// Event 26's text (`ForScript_StringToInt`: no number is 0).
    pub fn set_from_text(&mut self, text: &str) {
        let frames = crate::cutscene::string_to_int(text);
        self.0 = (frames as f64 / 30.0) as f32;
    }

    /// The mode-4 enter (0x00A6B710) sets the phase to 0.0 before the start clip plays.
    pub fn clear(&mut self) {
        self.0 = 0.0;
    }

    /// `StartLeafClips`: with the loops armed (running) and the `Motion` weight at 0.01 or more they stay as they are (None);
    /// otherwise they restart `arg` plus the phase in, which is cleared.
    pub fn restart(&mut self, armed: bool, motion_weight: f32, arg: f32) -> Option<f32> {
        if armed && motion_weight >= 0.01 {
            return None;
        }
        Some(arg + std::mem::take(&mut self.0))
    }
}

/// The travel a stop or start clip has left (`MovementController::StopClipTravelLeft` 0x00A636B0): the distance from the
/// clip's gob translation at its playhead (`AnimClip::GetGobTranslation`; the clip's start, time 0, for the clip
/// the anim controller names by id, `GetTransitionClipId` 0x00A69BA0, else the held clip's own time when the controller is
/// stopping, state 3) to its end translation (the clip node's +0x20, the gob translation at its length), a 4-vector
/// distance with w 0, so metres. `end` and `at` are those two translations; `at` is `None` where the clip has no gob track
/// (the call fails). It is 0 when the controller has no anim controller (+0x74 0), its speed (+0xE0) is not above 0 (a
/// stopping controller's is 0 at once, state 3), there is no clip (no id and not stopping, or none held), or the clip has no
/// gob track. The caller picks the clip and the playhead; the controller's approach tests (ApproachGoalMoved 0x007A50F0,
/// FollowPath 0x00A64350 through [`crate::movement`]'s stop band) take this in place of 0.
pub fn stop_clip_travel_left(has_anim: bool, speed: f32, clip: Option<([f32; 3], Option<[f32; 3]>)>) -> f32 {
    if !has_anim || speed <= 0.0 {
        return 0.0;
    }
    let Some((end, Some(at))) = clip else {
        return 0.0;
    };
    let d = [end[0] - at[0], end[1] - at[1], end[2] - at[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn norm(v: [f32; 3]) -> [f32; 3] {
        let l = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.map(|x| x / l)
    }

    /// A run's step is cut climbing a slope only: level ground and downhill take all of it, straight up 30 degrees 0.675, and
    /// across the slope all of it.
    #[test]
    fn a_run_is_cut_climbing_a_slope() {
        let level = [0.0, 0.0, 1.0];
        assert_eq!(slope_factor(level, [0.0, 1.0, 0.0]), 1.0);
        let slope = norm([0.0, -0.5, 0.866_025_4]);
        assert!((slope_factor(slope, [0.0, 1.0, 0.0]) - (1.0 - 0.65 * 0.5)).abs() < 1e-5);
        assert_eq!(slope_factor(slope, [0.0, -1.0, 0.0]), 1.0);
        assert_eq!(slope_factor(slope, [1.0, 0.0, 0.0]), 1.0);
        // Straight into a wall's face: the most it cuts is 0.65 (0x00B596D8), so never to 0 with a unit facing.
        assert!((slope_factor([0.0, -1.0, 0.0], [0.0, 1.0, 0.0]) - 0.35).abs() < 1e-6);
    }

    /// 0x00821A40: one of {4, 1, 6} and neither 3.
    #[test]
    fn a_pair_of_actors_collides_by_the_group_table() {
        assert!(actors_collide(4, 4));
        assert!(actors_collide(4, 5));
        assert!(actors_collide(5, 1));
        assert!(actors_collide(6, 0));
        assert!(!actors_collide(5, 5));
        assert!(!actors_collide(0, 2));
        assert!(!actors_collide(4, 3));
        assert!(!actors_collide(3, 1));
    }

    /// A drive steps along its desired direction by the speed times the frame, with no waypoint to reach or stop at (a one-metre
    /// path's step was cut at the metre and ended at a cell not walkable).
    #[test]
    fn a_drive_steps_along_its_direction_with_no_end() {
        let mut at = [3.0, 4.0];
        for _ in 0..1000 {
            at = step_position(at, [1.0, 0.0], 3.5, 0.01);
        }
        assert!((at[0] - 38.0).abs() < 1e-2 && (at[1] - 4.0).abs() < 1e-2, "{at:?}");
    }

    /// The speed eases at 8 m/s a second (`UpdateSpeed`): from rest to a 3.5 m/s run in 0.44 s, covering 0.77 m, not 3.5 m/s
    /// at once; and it never passes the speed wanted, up or down.
    #[test]
    fn the_set_off_eases_at_eight_metres_a_second_squared() {
        let dt = 1.0 / 100.0;
        let (mut speed, mut covered) = (0.0_f32, 0.0_f32);
        for frame in 1..=20 {
            speed = eased_speed(speed, 3.5, dt);
            covered += speed * dt;
            if frame == 10 {
                assert!((speed - 0.8).abs() < 1e-5, "{speed}");
            }
        }
        assert!((speed - 1.6).abs() < 1e-5 && covered < 0.2, "{speed} {covered}");
        for _ in 0..100 {
            speed = eased_speed(speed, 3.5, dt);
        }
        assert_eq!(speed, 3.5);
        assert_eq!(eased_speed(0.2, 0.0, 1.0), 0.0);
        assert!((eased_speed(3.5, 0.0, dt) - 3.42).abs() < 1e-5);
    }

    /// The follower's step: a waypoint within the step is the target and passed, a farther one is stepped toward.
    #[test]
    fn the_follower_passes_a_near_waypoint_and_steps_toward_a_far_one() {
        assert_eq!(follow([1.0, 1.0], [0.1, 0.0], 0.2), ([1.1, 1.0], true));
        let (to, passed) = follow([0.0, 0.0], [3.0, 4.0], 1.0);
        assert!(!passed && (to[0] - 0.6).abs() < 1e-6 && (to[1] - 0.8).abs() < 1e-6);
    }

    /// The walk and run cycles' rate: below, between and above the two speeds.
    #[test]
    fn the_move_rate_follows_the_cycles() {
        let (walk, run) = ((1.5, 1.5), (3.5, 3.0));
        assert!((move_rate(0.75, walk, run) - 0.5).abs() < 1e-6);
        assert!((move_rate(1.5, walk, run) - 1.0).abs() < 1e-6);
        assert!((move_rate(3.5, walk, run) - 3.5 / 3.0).abs() < 1e-6);
        assert!((move_rate(7.0, walk, run) - 7.0 / 3.0).abs() < 1e-6);
    }

    /// MoveUpdate 0x007A9130: the search block's settling and count restart (see [`search_block`]).
    #[test]
    fn a_search_by_the_path_end_alone_neither_settles_nor_restarts_the_count() {
        // Flag 3: both, a search under way or not (a target that keeps moving restarts the search each update, 0x007A9240).
        // State 2: the settling, the count kept. The path's end alone, or a search under way asked again: neither.
        let block = |settles, restarts| SearchBlock { settles, restarts };
        assert_eq!(search_block(true, false), block(true, true));
        assert_eq!(search_block(false, true), block(true, false));
        assert_eq!(search_block(true, true), block(true, false));
        assert_eq!(search_block(false, false), block(false, false));
    }

    /// A corpse is placed plainly (ApplyRootMotion 0x006A3150, +0x420 set): the clip's x and y, the ground's z, never a z
    /// the clip or a table under it gives.
    #[test]
    fn a_dead_creatures_root_motion_is_a_plain_placement_at_the_ground() {
        assert_eq!(plain_placement([-1.5, -3.3, 0.83], 0.0), [-1.5, -3.3, 0.0]);
    }

    #[test]
    fn the_lerp_closes_on_its_target_by_the_end_time() {
        let (from, target) = ([0.0; 3], [3.0, 0.0, 0.0]);
        // A step of 17 ms with 341 ms left covers a twentieth of the way; the last step, all that is left.
        let p = lerp_toward(from, target, 17, 17, 341);
        assert!((p[0] - 3.0 * 17.0 / 324.0).abs() < 1e-5, "{p:?}");
        assert_eq!(lerp_toward(from, target, 400, 17, 341), target);
        // Past the end it holds.
        assert_eq!(lerp_toward([1.0, 0.0, 0.0], target, 17, 341, 341), [1.0, 0.0, 0.0]);
        // Frames of 17 ms reach the target at the end.
        let (mut at, mut ms) = (from, 0);
        while ms < 341 {
            ms += 17;
            at = lerp_toward(at, target, 17, ms, 341);
        }
        assert!((at[0] - target[0]).abs() < 1e-4, "{at:?}");
    }

    #[test]
    fn the_yaw_takes_the_shortest_way() {
        let y = lerp_yaw(3.0, -3.0, 50, 50, 100);
        assert!((y - (std::f32::consts::TAU - 3.0)).abs() < 1e-4, "{y}");
    }

    /// The loops take up where the last event 26 said, once; loops already running are left alone (0x00A69AD0).
    #[test]
    fn the_loops_restart_at_the_phase_a_clip_left_once() {
        let mut p = LeafPhase::default();
        p.set_from_text(" 15 ");
        assert_eq!(p.restart(true, 1.0, 0.0), None);
        assert_eq!(p.restart(true, 0.0, 0.0), Some(0.5));
        assert_eq!(p.restart(false, 0.0, 0.0), Some(0.0));
    }

    /// The travel left is the distance from the playhead to the clip's end, 0 without an anim controller, speed, clip or track.
    #[test]
    fn the_stop_clips_travel_left_is_the_distance_to_its_end() {
        let end = [0.0, 0.8, 0.0];
        assert!((stop_clip_travel_left(true, 3.0, Some((end, Some([0.0, 0.0, 0.0])))) - 0.8).abs() < 1e-6);
        assert!((stop_clip_travel_left(true, 3.0, Some((end, Some([0.0, 0.5, 0.0])))) - 0.3).abs() < 1e-6);
        assert_eq!(stop_clip_travel_left(false, 3.0, Some((end, Some([0.0; 3])))), 0.0);
        assert_eq!(stop_clip_travel_left(true, 0.0, Some((end, Some([0.0; 3])))), 0.0);
        assert_eq!(stop_clip_travel_left(true, 3.0, Some((end, None))), 0.0);
        assert_eq!(stop_clip_travel_left(true, 3.0, None), 0.0);
    }

    /// The text is `wcstol` base 0 over 30 (seconds), and a new start zeroes what an earlier clip left.
    #[test]
    fn the_phase_is_frames_at_30_and_a_start_clears_it() {
        let mut p = LeafPhase::default();
        for (text, secs) in [
            ("34", 34.0 / 30.0),
            ("4", 4.0 / 30.0),
            ("0x1E", 1.0),
            ("012", 10.0 / 30.0),
            ("x", 0.0),
        ] {
            p.set_from_text(text);
            assert_eq!(p.restart(false, 0.0, 0.0), Some(secs as f32), "{text}");
        }
        p.set_from_text("21");
        p.clear();
        assert_eq!(p.restart(false, 0.0, 0.0), Some(0.0));
    }
}
