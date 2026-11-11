//! An attack's approach to a target beyond reach (#437): what `CSSubActionHandler::ApproachRanged` (sub-action 15, 0x007AA200)
//! and the move update it runs (`CSSubActionHandler::MoveUpdate` 0x007A9130) make of a far target, and the ends the exe gives
//! the walk: arrival in the band with a sight, the sight given up at both personal spaces, the standing counter, the timeout.
//! The walker here is moved by the test along a straight line, as the movement controller would along its path.

use paragon_core::Stall;
use paragon_core::approach::{Approach, Ranged};
use paragon_core::movement::{advance_along_path, grown_path_next};

/// `MoveUpdate` 0x007A9130 with a search under way (flag 4, RequestPath 0x0073EA80 answering 2 or 3 each update): the path grows
/// in place and the walker goes on along it at its speed, keeping the waypoint index it had (`NextWaypoint` 0x00A625E0; only
/// `AdvanceWaypoint` 0x00A63E10 moves it). A walker that has just landed on a waypoint is not sent back to it: #437's hero stood
/// pinned on its path's second point for 1.4 s, its speed climbing, while each grown path re-aimed it there.
#[test]
fn move_update_walks_on_along_a_path_that_grows_under_it() {
    // Waypoints every 20 cm along -y, a step of 10 cm: the walker lands on each one in turn.
    let points = |n: usize| (0..n).map(|i| [0.0, -0.2 * i as f32]).collect::<Vec<[f32; 2]>>();
    let mut path = points(3);
    let (mut here, mut next, mut previous) = ([0.0, 0.0], 1, [0.0, -1.0]);
    let mut standing = 0;
    for update in 0..60 {
        let advance = advance_along_path(here, &path, next, 0.0, 0.1, previous, update == 0);
        // A step that lands a hair short of a waypoint takes the next update to pass it, standing (the follower's own
        // rule); a walker sent back to the waypoint it stands on would stand on every update after.
        standing = if advance.position == here { standing + 1 } else { 0 };
        assert!(standing < 2, "the walker stands on {here:?} at update {update}");
        here = advance.position;
        previous = advance.direction;
        if advance.passed {
            next += 1;
        }
        // The search's next call: two points more.
        path = points(path.len() + 2);
        next = grown_path_next(next, path.len());
    }
    assert!(here[1] < -4.0, "it walked on along the grown path, to {here:?}");
}

/// A staff or a bow's Range (bitm_base), the ranged approach's float 0 (`Commands::AttackStart` 0x00742FD0 at 0x0074307E).
const RANGE: f32 = 45.0;
/// Both personal spaces, a human's and a wolf's (apr_base PerSpace 0.35 and 0.45): float 1 and the sight cut's floor.
const SPACES: f32 = 0.8;

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Walks a ranged approach from `start` toward a target at the origin, `step` metres an update, the target seen within
/// `seen_within`; answers where the approach answered 1 (over), or none if it never did within `updates`.
fn walk_ranged(start: [f32; 2], step: f32, seen_within: f32, updates: usize) -> Option<[f32; 2]> {
    let target = [0.0, 0.0];
    let mut here = start;
    let mut approach = Approach::new(0.0, None);
    for _ in 0..updates {
        let run = Ranged {
            here,
            target,
            most: RANGE,
            least: SPACES,
            sight: distance(here, target) <= seen_within,
            spaces: SPACES,
            stop_left: 0.0,
        };
        // The goal (PlainApproachGoal 0x007A31C0): the target's place with the least distance toward the walker.
        let toward = [here[0] / distance(here, target), here[1] / distance(here, target)];
        if approach.ranged_over(run, || [toward[0] * SPACES, toward[1] * SPACES]) {
            return Some(here);
        }
        let goal = approach.band_goal().expect("a far target gives the walk a goal");
        let left = distance(here, goal);
        let t = (step / left).min(1.0);
        here = [here[0] + (goal[0] - here[0]) * t, here[1] + (goal[1] - here[1]) * t];
    }
    None
}

/// `ApproachRanged` 0x007AA200: a target just past the weapon's range is not in reach at the first run (the band test at
/// 0x007AA43B fails, so no answer 1 at 0x007AA47B), and a target the attacker cannot see keeps it walking: each update in the
/// band without a sight cuts float 2 by a metre (`MoveUpdate` 0x007A973E) and the walk goes on, until the target is seen.
/// So the attack ordered on a wolf 45.2 m off behind a rise walks in to where it sees it, as vanilla does.
#[test]
fn approach_ranged_walks_in_until_the_target_is_seen() {
    let start = [0.0, 45.16];
    // Seen from 15 m: the approach ends there, not at the range nor where it began.
    let ended = walk_ranged(start, 0.1, 15.0, 10_000).expect("the approach ends");
    let d = distance(ended, [0.0, 0.0]);
    assert!(d <= 15.0, "it ends only once the target is seen, at {d} m");
    assert!(d > 13.0, "and as soon as it is, at {d} m");
    // Seen from the start: still out of the band by its 16 cm, so it walks the few centimetres in, then shoots.
    let ended = walk_ranged(start, 0.1, 100.0, 10_000).expect("the approach ends");
    assert!(distance(ended, [0.0, 0.0]) <= RANGE + 0.05);
    assert!(distance(ended, start) < 0.5, "it walks only into the band");
}

/// `MoveUpdate` 0x007A973E..0x007A976E: a target never seen is given up only when a cut would take float 2 to both personal
/// spaces (the -6, turned into the answer 1 by the flags' bit 4): the walker has then come all the way in, never sooner.
#[test]
fn move_update_gives_up_the_sight_only_at_the_personal_spaces() {
    let ended = walk_ranged([0.0, 45.16], 0.1, -1.0, 10_000).expect("the approach is given up");
    let d = distance(ended, [0.0, 0.0]);
    assert!(
        d < SPACES + 2.0,
        "it walks in to the target before it gives up, at {d} m"
    );
}

/// The approach's other ends (`MoveUpdate` 0x007A9130 at 0x007A97DA..0x007A9830; `ApproachTimedOut` 0x007A2210): a command
/// with no float 5 (the player's own attack) never times out, and the standing counter fails only a walker whose every
/// update's step is under 2 cm (0.0004 squared, 0x007A9768) for more than 1 s, doubled out of combat. A walker that walks
/// is never failed for standing, however long the walk.
#[test]
fn a_walking_approach_has_no_end_but_its_arrival() {
    let mut approach = Approach::new(0.0, None);
    for _ in 0..10_000 {
        approach.tick_approach_timer(16);
    }
    assert!(!approach.timed_out(), "no float 5, no timeout");

    let mut walking = Stall::default();
    walking.restart();
    for i in 0..600 {
        // 3 cm each 16 ms update: under 2 m/s.
        assert!(
            !walking.stood([0.0, i as f32 * 0.03], 16.0, false, 4),
            "a walker never stands"
        );
    }

    let mut standing = Stall::default();
    standing.restart();
    let mut failed_at = None;
    for i in 0..300 {
        if standing.stood([0.0, i as f32 * 0.01], 16.0, false, 4) {
            failed_at = Some(i as f32 * 16.0);
            break;
        }
    }
    let ms = failed_at.expect("a walker creeping 1 cm an update stands");
    assert!((2000.0..2100.0).contains(&ms), "out of combat after 2 s, at {ms} ms");
}

/// `GetTransitionClipId` 0x00A69BA0: `EnterStop` (argument 1) gets the id anim event 0x19 named (+0x60); `StopClipTravelLeft`
/// and `StopTriggerGuard` (argument 0) get, in mode 8, the stop clip playing (+0x5C), whose travel they measure from time 0
/// (0x00A69BB9, 0x00A69BC0); the pause is none (0x00A69BC8); the global or the strafing byte switch it off (0x00A69BA8, 0x00A69BAD).
#[test]
fn get_transition_clip_id_names_the_playing_stop_clip_for_the_travel_queries() {
    use paragon_core::movement::{ANIM_MODE_STOP, get_transition_clip_id};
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
