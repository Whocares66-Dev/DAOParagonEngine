//! An attack's approach to a target beyond reach (#437): what `CSSubActionHandler::ApproachRanged` (sub-action 15,
//! 0x007AA200) and the move update it runs (`CSSubActionHandler::MoveUpdate` 0x007A9130) make of a far target, and the
//! ends the exe gives the walk: arrival in the band with a sight, the sight given up at both personal spaces, the
//! standing counter, the timeout. The walker here is moved by the test along a straight line, as the movement
//! controller would along its path.

use crate::ai::movement::{advance_along_path, grown_path_next};
use crate::game::approach::{Approach, Band};
use crate::game::combat::melee_ring::Stall;
use crate::math::Vec2;
use crate::math::Vec3;

/// `MoveUpdate` 0x007A9130 with a search under way (flag 4, RequestPath 0x0073EA80 answering 2 or 3 each update):
/// the path grows in place and the walker goes on along it at its speed, keeping the waypoint index it had
/// (`NextWaypoint` 0x00A625E0; only `AdvanceWaypoint` 0x00A63E10 moves it). A walker that has just landed on a
/// waypoint is not sent back to it: #437's hero stood pinned on its path's second point for 1.4 s, its speed
/// climbing, while each grown path re-aimed it there.
#[test]
fn move_update_walks_on_along_a_path_that_grows_under_it() {
    // Waypoints every 20 cm along -y, a step of 10 cm: the walker lands on each one in turn.
    let points = |n: usize| (0..n).map(|i| Vec2::new(0.0, -0.2 * i as f32)).collect::<Vec<Vec2>>();
    let mut path = points(3);
    let (mut here, mut next, mut previous) = (Vec2::new(0.0, 0.0), 1, Vec2::new(0.0, -1.0));
    let mut standing = 0;
    for update in 0..60 {
        let advance = advance_along_path(here, &path, next, 0.0, 0.1, previous, update == 0);
        // A step that lands a hair short of a waypoint takes the next update to pass it, standing (the follower's
        // own rule); a walker sent back to the waypoint it stands on would stand on every update after.
        standing = if advance.position == here { standing + 1 } else { 0 };
        assert!(standing < 2, "the walker stands on {here:?} at update {update}");
        here = advance.position;
        previous = advance.direction;
        if advance.passed {
            next += 1;
        }
        // The search's next call: two points more.
        path = points(path.len() + 2);
        next = grown_path_next(next, path.len(), 1);
    }
    assert!(here.y < -4.0, "it walked on along the grown path, to {here:?}");
}

/// A staff or a bow's Range (bitm_base), the ranged approach's float 0 (`Commands::AttackStart` 0x00742FD0 at
/// 0x0074307E).
const RANGE: f32 = 45.0;
/// Both personal spaces, a human's and a wolf's (apr_base PerSpace 0.35 and 0.45): float 1 and the sight cut's
/// floor.
const SPACES: f32 = 0.8;

/// Walks a ranged approach from `start` toward a target at the origin, `step` metres an update, the target seen
/// within `seen_within`: the first run's band and sight (`ApproachRanged` 0x007AA200 at 0x007AA47B), then each update's
/// band about the goal with its sight cut (the walks' end, `crate::game::carry_out::walk::Walk::ends_in_band`, over
/// [`crate::game::combat::attack::reach::ranged_run`]); answers where the approach answered 1 (over), or none if it
/// never did within `updates`.
fn walk_ranged(start: Vec2, step: f32, seen_within: f32, updates: usize) -> Option<Vec2> {
    let target = Vec2::new(0.0, 0.0);
    let mut here = start;
    let sight = |here: Vec2| here.distance(target) <= seen_within;
    if crate::game::combat::melee_ring::within_band(here, target, RANGE, SPACES) && sight(here) {
        return Some(here);
    }
    // The goal (PlainApproachGoal 0x007A31C0): the target's place with the least distance toward the walker.
    let toward = Vec2::new(here.x / here.distance(target), here.y / here.distance(target));
    let mut band = Band::ranged(toward * SPACES, RANGE, SPACES);
    for _ in 0..updates {
        let (arrived, float2, gave_up) =
            crate::game::combat::attack::reach::ranged_run(band.holds(here), sight(here), band.float2, SPACES);
        band.float2 = float2;
        if arrived || gave_up {
            return Some(here);
        }
        let left = here.distance(band.goal);
        let t = (step / left).min(1.0);
        here = Vec2::new(here.x + (band.goal.x - here.x) * t, here.y + (band.goal.y - here.y) * t);
    }
    None
}

/// `ApproachRanged` 0x007AA200: a target just past the weapon's range is not in reach at the first run (the band
/// test at 0x007AA43B fails, so no answer 1 at 0x007AA47B), and a target the attacker cannot see keeps it walking:
/// each update in the band without a sight cuts float 2 by a metre (`MoveUpdate` 0x007A973E) and the walk goes on,
/// until the target is seen. So the attack ordered on a wolf 45.2 m off behind a rise walks in to where it sees it,
/// as vanilla does.
#[test]
fn approach_ranged_walks_in_until_the_target_is_seen() {
    let start = Vec2::new(0.0, 45.16);
    // Seen from 15 m: the approach ends there, not at the range nor where it began.
    let ended = walk_ranged(start, 0.1, 15.0, 10_000).expect("the approach ends");
    let d = ended.distance(Vec2::new(0.0, 0.0));
    assert!(d <= 15.0, "it ends only once the target is seen, at {d} m");
    assert!(d > 13.0, "and as soon as it is, at {d} m");
    // Seen from the start: still out of the band by its 16 cm, so it walks the few centimetres in, then shoots.
    let ended = walk_ranged(start, 0.1, 100.0, 10_000).expect("the approach ends");
    assert!(ended.distance(Vec2::new(0.0, 0.0)) <= RANGE + 0.05);
    assert!(ended.distance(start) < 0.5, "it walks only into the band");
}

/// `MoveUpdate` 0x007A973E..0x007A976E: a target never seen is given up only when a cut would take float 2 to both
/// personal spaces (the -6, turned into the answer 1 by the flags' bit 4): the walker has then come all the way in,
/// never sooner.
#[test]
fn move_update_gives_up_the_sight_only_at_the_personal_spaces() {
    let ended = walk_ranged(Vec2::new(0.0, 45.16), 0.1, -1.0, 10_000).expect("the approach is given up");
    let d = ended.distance(Vec2::new(0.0, 0.0));
    assert!(
        d < SPACES + 2.0,
        "it walks in to the target before it gives up, at {d} m"
    );
}

/// The approach's other ends (`MoveUpdate` 0x007A9130 at 0x007A97DA..0x007A9830; `ApproachTimedOut` 0x007A2210): a
/// command with no float 5 (the player's own attack) never times out, and the standing counter fails only a walker
/// whose every update's step is under 2 cm (0.0004 squared, 0x007A9768) for more than 1 s, doubled out of combat. A
/// walker that walks is never failed for standing, however long the walk.
#[test]
fn a_walking_approach_has_no_end_but_its_arrival() {
    let mut approach = Approach::default();
    for _ in 0..10_000 {
        approach.tick_approach_timer(16.0);
    }
    assert!(!approach.timed_out(None), "no float 5, no timeout");

    let mut walking = Stall::default();
    walking.restart();
    for i in 0..600 {
        // 3 cm each 16 ms update: under 2 m/s.
        assert!(
            !walking.stood(Vec2::new(0.0, i as f32 * 0.03), 16.0, false, 4),
            "a walker never stands"
        );
    }

    let mut standing = Stall::default();
    standing.restart();
    let mut failed_at = None;
    for i in 0..300 {
        if standing.stood(Vec2::new(0.0, i as f32 * 0.01), 16.0, false, 4) {
            failed_at = Some(i as f32 * 16.0);
            break;
        }
    }
    let ms = failed_at.expect("a walker creeping 1 cm an update stands");
    assert!((2000.0..2100.0).contains(&ms), "out of combat after 2 s, at {ms} ms");
}

/// Sophia walks about 1.54 m/s to the first circle at Soldier's Peak. At 120 Hz
/// every frame moves her less than 2 cm, but she crosses the room in four seconds.
#[test]
fn a_high_refresh_walk_reaches_the_circle_but_jitter_still_stalls() {
    for hz in [60, 90, 120, 144, 240] {
        let ms = 1000.0 / hz as f32;
        let mut walk = Stall::default();
        let mut blocked = Stall::default();
        let mut failed = None;
        for i in 0..=4 * hz {
            let here = Vec2::new(-2.6, 21.0 + 1.54 * i as f32 / hz as f32);
            assert!(!walk.stood(here, ms, false, 4), "stopped at {here:?} at {hz} Hz");
            let jitter = Vec2::new(0.0, (i % 2) as f32 * 0.015);
            if failed.is_none() && blocked.stood(jitter, ms, false, 4) {
                failed = Some(i);
            }
        }
        assert!(
            matches!(failed, Some(i) if (2 * hz..=2 * hz + 1).contains(&i)),
            "{hz} Hz: {failed:?}"
        );
    }
}

/// `GetTransitionClipId` 0x00A69BA0: `EnterStop` (argument 1) gets the id anim event 0x19 named (+0x60);
/// `StopClipTravelLeft` and `StopTriggerGuard` (argument 0) get, in mode 8, the stop clip playing (+0x5C), whose
/// travel they measure from time 0 (0x00A69BB9, 0x00A69BC0); the pause is none (0x00A69BC8); the global or the
/// strafing byte switch it off (0x00A69BA8, 0x00A69BAD).
#[test]
fn get_transition_clip_id_names_the_playing_stop_clip_for_the_travel_queries() {
    use crate::ai::movement::{ANIM_MODE_STOP, get_transition_clip_id};
    // Entering: the named id only.
    assert_eq!(get_transition_clip_id(true, false, true, ANIM_MODE_STOP, 7, 4), 4);
    // The travel queries while a stop plays: the playing clip, not the (cleared) named one.
    assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 7, 0), 7);
    // Another mode, or nothing playing: the named id.
    assert_eq!(get_transition_clip_id(true, false, false, 2, 7, 4), 4);
    assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 0, 4), 4);
    // The pause is none, either way it was chosen.
    assert_eq!(get_transition_clip_id(true, false, false, ANIM_MODE_STOP, 1, 0), 0);
    assert_eq!(get_transition_clip_id(true, false, true, 0, 0, 1), 0);
    // Switched off.
    assert_eq!(get_transition_clip_id(false, false, false, ANIM_MODE_STOP, 7, 4), 0);
    assert_eq!(get_transition_clip_id(true, true, false, ANIM_MODE_STOP, 7, 4), 0);
}

/// The tests of the combat state (`MoveUpdate` 0x007A9130's run, 0x007A9397: the first dword non-zero; its standing
/// limit, 0x007A9818-0x007A9829: that and the byte +0xCFC; `IsInCombat` 0x006A2580, `GetMovementMode` 0x00745250:
/// the dword equal to 1).
#[test]
fn the_combat_state_is_tested_as_each_exe_function_tests_it() {
    /// Fixture: a combat state other than 1, set for the run and the limit, and no `IsInCombat`.
    const OTHER_COMBAT_STATE: i32 = 2;

    use crate::game::approach::{fighting, is_in_combat, quick_stall};
    let (mut w, area) = crate::test_support::world();
    let c = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
    assert!(!fighting(&w, c) && !is_in_combat(&w, c) && !quick_stall(&w, c));
    w.creature_data_mut(c)
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::from_script(
            OTHER_COMBAT_STATE,
        ));
    assert!(fighting(&w, c));
    assert!(!is_in_combat(&w, c));
    assert!(
        quick_stall(&w, c),
        "before the host has said, every creature is flagged"
    );
    w.creature_data_mut(c)
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::InCombat);
    assert!(is_in_combat(&w, c));
    // The limit needs the byte +0xCFC as well: a creature the host did not flag has the doubled limit.
    w.slice_mut().set_flagged([]);
    assert!(fighting(&w, c) && !quick_stall(&w, c));
    w.slice_mut().set_flagged([c]);
    assert!(quick_stall(&w, c));
}

/// `IsInCombat` (0x006A2580, CMP [[+0xC60]],1 / SETZ): the combat state equal to 1, not a non-zero test; no state
/// at all reads as 0.
#[test]
fn is_in_combat_is_the_state_equal_to_one_not_merely_set() {
    use crate::game::approach::is_in_combat;
    use crate::game::combat::combat_data::CombatState;
    let (mut w, area) = crate::test_support::world();
    let c = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
    #[rustfmt::skip]
    let rows = [
        ("no state", CombatState::Out, false),
        ("in combat", CombatState::InCombat, true),
        ("0", CombatState::from_script(0), false),
        ("2", CombatState::from_script(2), false),
        ("3", CombatState::from_script(3), false),
        ("-1", CombatState::from_script(-1), false),
    ];
    for (case, state, fights) in rows {
        w.creature_data_mut(c).combat.set_state(state);
        assert_eq!(is_in_combat(&w, c), fights, "{case}");
    }
}

/// `CCPlaceable::InMeleeReach` (0x0074D0A0) as slot 33's arrival of a use: not for a door (+0x638 is 1,
/// 0x007AA893), whose walk ends by the band alone; for any other placeable the walker within 1.0 of its centre, or
/// no farther than the spot, has arrived. A later run of `ApproachMelee` (0x007AA560) asks slot 33 only of a target
/// whose placeable cast (slot 0x24, 0x007AA89A..0x007AA89E) is not null: a waypoint's walk ends by the band alone,
/// however near the walker is.
#[test]
fn a_use_arrives_by_in_melee_reach_unless_the_placeable_is_a_door() {
    /// Fixture: a place on the chest's x axis inside the 1.0 reach.
    const INSIDE: Vec3 = Vec3::new(0.5, 0.0, 0.0);
    /// Fixture: a place on the chest's x axis beyond the reach.
    const BEYOND: Vec3 = Vec3::new(2.0, 0.0, 0.0);
    /// Fixture: a spot on the chest's x axis nearer than BEYOND.
    const NEARER_SPOT: Vec3 = Vec3::new(1.5, 0.0, 0.0);
    /// Fixture: a spot on the chest's x axis farther than any walker here.
    const FAR_SPOT: Vec3 = Vec3::new(3.0, 0.0, 0.0);
    // In 3-D: a walker 2 m above is no nearer than the spot on the ground at 1.5.
    /// Fixture: a walker 2 m above the chest.
    const ABOVE: Vec3 = Vec3::new(0.0, 0.0, 2.0);

    use crate::game::approach::use_arrived;
    use crate::world::state::object::ObjectType;
    let (mut w, area) = crate::test_support::world();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(0.0, 0.0, 0.0));
    assert!(use_arrived(&w, chest, INSIDE, FAR_SPOT));
    assert!(!use_arrived(&w, chest, BEYOND, NEARER_SPOT));
    assert!(use_arrived(&w, chest, NEARER_SPOT, BEYOND));
    assert!(!use_arrived(&w, chest, ABOVE, NEARER_SPOT));
    if let Some(h) = w.placeable_mut(chest) {
        h.base_type = Some(1);
    }
    assert!(!use_arrived(&w, chest, INSIDE, FAR_SPOT));
    let waypoint = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
    assert!(!use_arrived(&w, waypoint, INSIDE, Vec3::ZERO));
}

/// `CCArea::ObjectsNearCreature` (0x0073F0E0): the creatures come in the area's k-d tree's walk order
/// (`SpatialQueryNode` 0x00685B50 over `BuildCreatureTreeNode` 0x00685D20's tree), nearer side of each branch
/// first, not by id.
#[test]
fn creatures_in_the_way_come_in_the_trees_walk_order() {
    /// Fixture: how far either side of the mover the neighbours stand on x.
    const APART: f32 = 0.9;

    let (mut w, area) = crate::test_support::world();
    let west = crate::test_support::creature(&mut w, area, 1, Vec3::new(-APART, 0.0, 0.0));
    let me = crate::test_support::creature(&mut w, area, 1, Vec3::new(0.0, 0.0, 0.0));
    let east = crate::test_support::creature(&mut w, area, 1, Vec3::new(APART, 0.0, 0.0));
    for c in [west, me, east] {
        w.activity_mut(c).unwrap().active = true;
    }
    let see = |_: &crate::world::World, _: u32, _: u32| true;
    crate::world::area::creature_tree::rebuild_creature_trees(&mut w, &|_, _| Some(crate::world::rooms::RoomMask::ALL));
    let f = crate::scripting::delivery::functions(&mut w);
    // The root splits x at -0.9 (the left tail), the query centre is past it: the right side first, whose y split
    // puts the centre's own leaf, then the east one; the west leaf last. By id it would be west, east.
    let order: Vec<u32> = crate::ai::in_way::near(f.game.world, f.game.tables, me, &see)
        .iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(order, vec![east, west]);
}
