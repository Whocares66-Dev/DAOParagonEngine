//! RequestPath integration with the movement controller.
use super::*;

/// While a path's start was replaced by the fan search, the creature left where it stood, the path follower shall walk
/// to the path's first point before its second; a path that starts at the creature is walked from its second point.
/// [RequestPath 0x0073EA80: 0x0073ECFE; AdvanceAlongPath 0x00A63F40: 0x00A64048, 0x00A6404E; Reset 0x00A62890]
#[test]
fn a_path_whose_start_the_fan_search_found_is_walked_from_its_first_point() {
    let g = grid();
    let (open, blocked) = (centre(&g, 8, 1), centre(&g, 2, 2));
    let mut search = None;
    let ground = Ground::flat(0.0);
    let Answer::Path { points, .. } = request_once(&g, &mut search, blocked, open, Some(&ground)).answer else {
        panic!("the first call answers with the path");
    };
    assert!(search.as_ref().is_some_and(PathSearch::starts_away_from_mover));
    assert_eq!(PathSearch::first_waypoint(search.as_ref()), 0);
    assert!(
        points[0].xy().distance(blocked) > 0.0,
        "the path starts away from the creature"
    );
    // The follower, where the creature stands, steps toward the path's first point.
    let mut c = MovementController {
        next: PathSearch::first_waypoint(search.as_ref()),
        path: points.clone(),
        search,
        ..MovementController::default()
    };
    c.set_off();
    let here = blocked.extend(points[0].z);
    let (f, stepped) = step_frame(&mut c, frame(here, Vec3::Y, FRAME_MS));
    assert!(stepped.is_some());
    assert!(
        f.position.xy().distance(points[0].xy()) < here.xy().distance(points[0].xy()),
        "toward the first point: {:?}",
        f.position
    );
    // A start that is free: the path starts at the creature, whose follower skips that point.
    let mut plain = None;
    request_once(&g, &mut plain, open, blocked, None);
    assert!(!plain.as_ref().is_some_and(PathSearch::starts_away_from_mover));
    assert_eq!(PathSearch::first_waypoint(plain.as_ref()), 1);
    assert_eq!(PathSearch::first_waypoint(None), 1, "a path no search gave");
}
