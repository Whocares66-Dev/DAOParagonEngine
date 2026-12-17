//! The physics answers of a safe-place search over the level's collision: IsLocationSafe's ray across a footprint
//! ([`ray_clear`]), and the safe spot the commands and the snap ask for, whose rule is core's
//! (`WalkGrid::get_safe_location` and `WalkGrid::nearest_free`, `CCArea::GetSafeLocation` 0x0073E370 and `NearestFree`
//! 0x0073E7F0) over the area's scene ([`crate::movement::walkgrid::SceneOf`]).

use crate::movement::ground::{Ground, walk_scene};
use crate::movement::walkgrid::SceneOf;
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use paragon_core::ai::pathfinding::placement::SafeLocationAsk;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::physics::physics_scene::SEGMENT_MIN_SQUARED;
use paragon_core::world::placement::{Placed, SafeProbe, SafeSearch};

/// The safe spot about `at` within `max_radius` over the area's scene: toward a direction (the snap of a moving
/// creature, 0x006B18A9, which has no reachable flag) NearestFree's, else GetSafeLocation's with snap 1 and a least
/// radius of 0, as every caller here asks it; the probe's radius is the mover's (`PlainApproachGoal` 0x007A31C0 passes
/// `CCCreature::Movement`). None where nothing is safe.
pub fn safe_spot(
    grid: &WalkGrid,
    at: [f32; 3],
    max_radius: f32,
    reachable: bool,
    toward: Option<Vec2>,
    probe: &SafeProbe,
) -> Option<[f32; 3]> {
    let ground = walk_scene();
    let scene = SceneOf(ground.as_ref());
    let at = CoreVec3::from_array(at);
    let spot = if let Some(dir) = toward {
        grid.nearest_free(Some(&scene), at, dir.core(), max_radius, probe)
    } else {
        let ask = SafeLocationAsk {
            min_radius: 0.0,
            max_radius,
            reachable,
            snap: true,
        };
        match grid.get_safe_location(Some(&scene), at, ask, probe) {
            SafeSearch::Found(spot) => Some(spot),
            SafeSearch::Stopped(_) | SafeSearch::Nothing => None,
        }
    };
    spot.map(paragon_core::math::Vec3::to_array)
}

/// `CCArea::GetSafeLocation` (0x0073E370, core's `WalkGrid::get_safe_location`) over the area's scene, as asked.
pub fn get_safe_location(grid: &WalkGrid, at: [f32; 3], ask: SafeLocationAsk, probe: &SafeProbe) -> SafeSearch {
    let ground = walk_scene();
    let scene = SceneOf(ground.as_ref());
    grid.get_safe_location(Some(&scene), CoreVec3::from_array(at), ask, probe)
}

/// IsLocationSafe's ray at a candidate (DAOLib dev/PATHFINDING.md :61, :409, :415, 266466d, 0x0073DEA1..0x0073DF06 and
/// 0x0067CFA0, mask 0x02011134): from (x + s, y + s, z + 2 s) down to (x - s, y - s, z), both ends lifted 0.500001
/// (0xB0DAA0), s the probe's half. `CCArea::IsLocationSafe` (0x0073DE70) gives `IsSegmentClearExceptMover` (0x0067CFA0)
/// the low corner first and the high one second (stored at 0x0073DEEA and 0x0073DF01), and that casts from its second
/// point to its first (the pushes at 0x0067D091..0x0067D09F: the ray's origin `to`, its end `from`), so the ray runs
/// down. The closest hit alone decides: it passes when nothing is hit, or the closest is the mover's own controller
/// (flag 0x10 and the mover's id, 0x0067D0C9); the creatures' controllers, the mover's own among them, are tested here
/// as capsules in the scene's order (INFERRED: a creature shape's flags byte is 0x10 and its id is the creature's).
pub(crate) fn ray_clear(ground: Option<&Ground>, probe: &SafeProbe, at: [f32; 3]) -> bool {
    const LIFT: f32 = paragon_core::world::placement::RAY_LIFT;
    if !probe.creatures_clear(Vec2::new(at[0], at[1]).core()) {
        return false;
    }
    let s = probe.half;
    let from = Vec3::new(at[0] + s, at[1] + s, at[2] + 2.0 * s + LIFT);
    let to = Vec3::new(at[0] - s, at[1] - s, at[2] + LIFT);
    let direction = to - from;
    let reach = direction.length();
    let along = |placed: Placed| {
        let c = placed.controller;
        let CoreVec3 { x, y, z } = placed.feet;
        let mid = z + c.above;
        let a = Vec3::new(x, y, mid - c.height * 0.5);
        let b = Vec3::new(x, y, mid + c.height * 0.5);
        crate::creature::body_shapes::ray_capsule(from, direction, reach, a, b, c.radius)
    };
    // The closest hit alone decides (0x0067D0A9: the scene's closest-hit ray): the segment passes where nothing is hit,
    // or the hit has the controller flag 0x10 and the mover's id (0x0067D0C9, 0x0067D0D7), the mover's own controller;
    // a segment no longer than `Math::EPSILON` (0x00B26DD8) is not cast and meets nothing (0x0082DEB0).
    let mover = probe.mover.and_then(along);
    let blocks = |hit: f32| reach > SEGMENT_MIN_SQUARED && !matches!(mover, Some(own) if own <= hit);
    if ground
        .and_then(|g| g.segment_hit_distance(from.to_array(), to.to_array()))
        .is_some_and(blocks)
    {
        return false;
    }
    !probe.others.iter().filter_map(|&c| along(c)).any(blocks)
}

/// Part of `ScriptCommand::ISLOCATIONSAFE`: `ISLOCATIONSAFE`'s test (0x0065AF40 over `CCArea::IsLocationSafe`
/// 0x0073DE70, creatureCheck 0): the grid's IsFree at the spot with the path's radius 0.5 halved
/// ([`WalkGrid::is_free_with`], no stamps), and the one ray ([`ray_clear`]) over the level and the probe's controllers.
pub fn is_location_safe(grid: &WalkGrid, at: [f32; 3], probe: &SafeProbe) -> bool {
    // `WalkGrid::is_location_safe_in`: IsFree at the half radius (0x0073DE94), then the one ray (0x0073DF06,
    // [`ray_clear`]).
    let ground = walk_scene();
    let scene = SceneOf(ground.as_ref());
    grid.is_location_safe_in(Some(&scene), CoreVec3::from_array(at), probe)
}

#[cfg(test)]
mod physics_tests {
    use super::*;
    use crate::vector::ToCore;
    use paragon_core::math::Vec2 as CoreVec2;
    use paragon_core::world::placement::Controller;

    #[test]
    fn safety_rays_meet_controllers_at_the_correct_height() {
        let controller = Controller::new(1.7, 0.5);
        let probe = SafeProbe {
            half: 0.3,
            others: vec![Placed {
                controller,
                feet: Vec3::ZERO.core(),
            }],
            mover: None,
            discs: vec![],
        };
        assert!(!ray_clear(None, &probe, [0.0; 3]));
        assert!(ray_clear(None, &probe, [2.0, 0.0, 0.0]));
        assert!(ray_clear(None, &probe, [0.0, 0.0, 3.0]));
        // A probe of no size casts a segment of no length, which meets nothing (0x0082DEB0).
        let point_probe = SafeProbe { half: 0.0, ..probe };
        assert!(ray_clear(None, &point_probe, [0.0; 3]));
    }

    /// Fixture: a test controller's cylinder height.
    const BODY_HEIGHT: f32 = 1.0;
    /// Fixture: its radius.
    const BODY_RADIUS: f32 = 0.1;
    /// Fixture: its centre's height over the feet.
    const BODY_ABOVE: f32 = 0.9;
    /// Fixture: the feet of the nearer of two controllers along the ray, which starts at the footprint's high corner
    /// (x + s, y + s) and runs down to its low one (0x0067D091..0x0067D09F).
    const NEAR_FEET: CoreVec3 = CoreVec3::new(0.25, 0.25, 0.0);
    /// Fixture: the feet of the farther.
    const FAR_FEET: CoreVec3 = CoreVec3::new(-0.1, -0.1, 0.0);
    /// Fixture: the probe's half size.
    const PROBE_HALF: f32 = 0.35;

    /// `IsSegmentClearExceptMover` 0x0067CFA0: the closest hit alone decides, and the mover's own controller is the one
    /// hit that passes (the flag test 0x0067D0C9 and the id test 0x0067D0D7), wherever the others stand behind it.
    #[test]
    fn is_segment_clear_except_mover_lets_only_the_closest_hit_decide() {
        let body = |feet| Placed {
            controller: Controller {
                radius: BODY_RADIUS,
                height: BODY_HEIGHT,
                above: BODY_ABOVE,
            },
            feet,
        };
        let probe = |mover: Option<CoreVec3>, other: Option<CoreVec3>| SafeProbe {
            half: PROBE_HALF,
            others: other.map(body).into_iter().collect(),
            mover: mover.map(body),
            ..Default::default()
        };
        let at = [0.0; 3];
        assert!(ray_clear(None, &probe(None, None), at), "nothing is hit");
        assert!(
            ray_clear(None, &probe(Some(NEAR_FEET), Some(FAR_FEET)), at),
            "the mover first"
        );
        assert!(
            !ray_clear(None, &probe(Some(FAR_FEET), Some(NEAR_FEET)), at),
            "another first"
        );
        assert!(
            !ray_clear(None, &probe(None, Some(NEAR_FEET)), at),
            "another, and no mover"
        );
        assert!(ray_clear(None, &probe(Some(NEAR_FEET), None), at), "the mover alone");
    }

    /// Fixture: the radius of the level's ball a test's ray meets.
    const BALL_RADIUS: f32 = 0.05;
    /// Fixture: a ball on the footprint's diagonal ahead of the controller at [`FAR_FEET`] (the ray, running down from
    /// the high corner, is at z 1.1 at x = y = 0.25).
    const BALL_BEFORE: [f32; 3] = [0.25, 0.25, 1.1];
    /// Fixture: a ball on the diagonal behind that controller (the ray at x = y = -0.25 is at z 0.6).
    const BALL_BEHIND: [f32; 3] = [-0.25, -0.25, 0.6];

    /// `IsSegmentClearExceptMover` 0x0067CFA0 with the flag clear, as IsLocationSafe casts it: the level's shapes and
    /// the controllers are one closest-hit ray (0x0067D0A9). A level shape behind the mover's own controller lets it
    /// pass (0x0067D0C4..0x0067D0D7); one ahead of it, or with no mover hit, blocks it.
    #[test]
    fn is_segment_clear_except_mover_weighs_the_level_against_the_mover() {
        let ball = |at: [f32; 3]| {
            let g = Ground::empty();
            let added = g.add_trees(&[paragon_assets::TreeActor {
                objects: std::sync::Arc::new(vec![paragon_assets::TreeObject {
                    kind: 0,
                    position: [0.0; 3],
                    dimensions: [BALL_RADIUS, 0.0, 0.0],
                    angles: [0.0; 3],
                }]),
                at,
                yaw: 0.0,
                scale: 1.0,
            }]);
            assert_eq!(added, 1);
            g
        };
        let probe = |mover: Option<CoreVec3>| SafeProbe {
            half: PROBE_HALF,
            mover: mover.map(|feet| Placed {
                controller: Controller {
                    radius: BODY_RADIUS,
                    height: BODY_HEIGHT,
                    above: BODY_ABOVE,
                },
                feet,
            }),
            ..Default::default()
        };
        let at = [0.0; 3];
        let (before, behind) = (ball(BALL_BEFORE), ball(BALL_BEHIND));
        assert!(!ray_clear(Some(&behind), &probe(None), at), "the level's shape alone");
        assert!(
            ray_clear(Some(&behind), &probe(Some(FAR_FEET)), at),
            "the mover first, the level behind"
        );
        assert!(
            !ray_clear(Some(&before), &probe(Some(FAR_FEET)), at),
            "the level first, the mover behind"
        );
        let empty = Ground::empty();
        assert!(ray_clear(Some(&empty), &probe(None), at), "nothing is hit");
    }

    /// `CCArea::IsLocationSafe` 0x0073DE70 with a scene: the footprint ray passing (0x0073DF0D), creatureCheck's discs
    /// still decide (0x0073DF0F..0x0073DF49, `IsSegmentClearOfCreatures` 0x0073D780): a disc on the footprint's xy
    /// segment answers 0 though nothing is hit, and one off it does not.
    #[test]
    fn is_location_safe_tests_creature_checks_discs_after_a_clear_ray() {
        let empty = Ground::empty();
        let probe = |centre: CoreVec2| SafeProbe {
            half: PROBE_HALF,
            discs: vec![paragon_core::world::placement::Disc {
                id: 1,
                centre,
                radius: BODY_RADIUS,
            }],
            ..Default::default()
        };
        let at = [0.0; 3];
        let on = CoreVec2::new(0.0, 0.0);
        let off = CoreVec2::new(3.0, -3.0);
        assert!(!ray_clear(Some(&empty), &probe(on), at), "a disc on the footprint");
        assert!(ray_clear(Some(&empty), &probe(off), at), "a disc off it");
    }

    #[test]
    fn proof_zero_length_footprint_skips_the_controller_ray() {
        // IsSegmentClearExceptMover 0x0067CFA0 casts once under 0x2011134. RaycastClosestSegment
        // 0x0082DEB0 returns false before any shape test for coincident endpoints.
        let probe = SafeProbe {
            half: 0.0,
            others: vec![Placed {
                controller: Controller::new(1.7, 0.5),
                feet: Vec3::ZERO.core(),
            }],
            mover: None,
            discs: vec![],
        };
        let empty = Ground::empty();
        assert!(ray_clear(Some(&empty), &probe, [0.0; 3]));
    }
}
