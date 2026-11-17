//! A safe place found on the level's grid: the safe spot, the clear ray, GetSafeLocation.

use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use paragon_core::world::placement::SafeSearch;

/// `toward` is NearestFree's direction, for the snap of a moving creature (placement.rs).
/// `reachable` is GetSafeLocation's flag: a safe SetPosition and a jump ask 1, the snap's search (0x006B18E0) 0.
/// GetSafeLocation (0x0073E370) as a creature placed at run time asks it (a safe SetPosition, a jump;
/// DAOLib dev/PATHFINDING.md, "A. SetPosition" and "B. CommandJumpToObject"): the point itself if it is safe, else the first
/// safe point of the rings about it within `max_radius`, reachable from it; none where nothing is.
/// Safe is IsLocationSafe (0x0073DE70, `probe`): the grid's IsFree and the one ray across the creature's footprint
/// (0x0073DEA1..0x0073DF06, 0x0067CFA0; `ray_clear`). Its z is the ground's: the centre's GroundHeight (0x00685430) of the
/// given z, a ring point's that of the grid's cell height it is seeded with (0x0073DE20); without collision, those seeds.
pub fn safe_spot(
    grid: &WalkGrid,
    at: [f32; 3],
    max_radius: f32,
    reachable: bool,
    toward: Option<Vec2>,
    probe: &paragon_core::world::placement::SafeProbe,
) -> Option<[f32; 3]> {
    safe_spot_of(
        grid,
        at,
        max_radius,
        reachable,
        toward,
        probe,
        paragon_core::ai::pathfinding::Mover::default(),
    )
}

/// [`safe_spot`] for a creature whose mover is known: IsLocationSafe's IsFree (0x0073DEA1) is its own controller's, with its
/// personal space (`PlainApproachGoal` 0x007A31C0 passes `CCCreature::Movement`).
pub fn safe_spot_of(
    grid: &WalkGrid,
    at: [f32; 3],
    max_radius: f32,
    reachable: bool,
    toward: Option<Vec2>,
    probe: &paragon_core::world::placement::SafeProbe,
    mover: paragon_core::ai::pathfinding::Mover,
) -> Option<[f32; 3]> {
    // The snap's search for a moving creature is NearestFree (0x006B18A9), which has no reachable flag (it ends in
    // GetSafeLocation with 0).
    match toward {
        Some(dir) => {
            let centre = Vec2::new(at[0], at[1]).core();
            let ground = crate::movement::ground::current();
            let [_, _, given_z] = at;
            let ray = |p: paragon_core::math::Vec2| {
                let z = if p == centre { given_z } else { grid.grid_height_at(p) }; // CALL 0x0073E9C5
                ray_clear(ground.as_ref(), probe, [p.x, p.y, z])
            };
            let found = grid.nearest_free_with(centre, dir.core(), max_radius, mover, &ray)?;
            let seed = if found == centre {
                given_z
            } else {
                grid.grid_height_at(found)
            }; // CALL 0x0073E9C5
            let z = ground.map_or(seed, |g| g.height([found.x, found.y, seed]));
            Some([found.x, found.y, z])
        }
        None => match get_safe_location(grid, at, max_radius, mover.stamp_radius(), reachable, probe) {
            SafeSearch::Found(spot) => Some(spot.to_array()),
            SafeSearch::Stopped(_) | SafeSearch::Nothing => None,
        },
    }
}

/// The mask of the sphere test GetSafeLocation makes at a blocked point under the reachable flag (0x0073E447).
const SAFE_SPHERE_MASK: u32 = 0x0201_1124;
/// The sphere's radius at most (the double at 0x00B1B7D0 is compared with, the float at 0x00ADEEA8 taken instead: 0.15).
const SAFE_SPHERE_RADIUS: f32 = 0.15;

/// `CCArea::GetSafeLocation` (0x0073E370) with snap 1, creatureCheck 0 and a minimum radius of 0, as every caller here asks
/// it, and what it wrote: [`SafeSearch`]. In its order: the point put on the ground (`GroundHeight` 0x0073D520, the
/// ground's height at the given z), and returned if it is safe (0x0073E3DE); under the reachable flag, with the level's
/// collision, a sphere of min(the probe's half, 0.15) half a metre and a hair above the ground (0x0073E433..0x0073E481,
/// `OverlapSphereNearest` 0x006493E0, mask 0x2011124) that touches a shape stops the search there (0x0073E496: answer 0,
/// the point as `out`); a grid of no cell size ends it likewise (0x0073E4C1..0x0073E4D1); else the rings
/// ([`WalkGrid::get_safe_location_with`]), a found ring point's z the ground's (0x0073E75B). `stamp_radius` is the IsFree
/// radius times two: the path's +4 (0x00A62A90).
pub fn get_safe_location(
    grid: &WalkGrid,
    at: [f32; 3],
    max_radius: f32,
    stamp_radius: f32,
    reachable: bool,
    probe: &paragon_core::world::placement::SafeProbe,
) -> SafeSearch {
    get_safe_location_from(grid, at, 0.0, max_radius, stamp_radius, reachable, true, probe)
}

/// [`get_safe_location`] with GetSafeLocation's minimum radius (its 9th argument) and snap flag (its 7th) as given, as
/// `PartyFollow::SlotLocation` asks it (0x007607CD: snap 0, a minimum radius of both personal spaces): with snap 0 the
/// point keeps its z (no `GetGroundHeight`); a minimum radius other than 0 skips the test of the point itself
/// (`param_9 == 0.0` before `IsLocationSafe`) and starts the rings there.
pub fn get_safe_location_from(
    grid: &WalkGrid,
    at: [f32; 3],
    min_radius: f32,
    max_radius: f32,
    stamp_radius: f32,
    reachable: bool,
    snap: bool,
    probe: &paragon_core::world::placement::SafeProbe,
) -> SafeSearch {
    let centre = Vec2::new(at[0], at[1]).core();
    let ground = crate::movement::ground::current();
    let [x, y, given_z] = at;
    let snapped = if snap {
        ground.as_ref().map_or(given_z, |g| g.height(at))
    } else {
        given_z
    };
    let ray = |p: paragon_core::math::Vec2| {
        let z = if p == centre { snapped } else { grid.grid_height_at(p) }; // CALL 0x0073E5CC
        ray_clear(ground.as_ref(), probe, [p.x, p.y, z])
    };
    let point = paragon_core::math::Vec3::new(x, y, snapped);
    if min_radius == 0.0 && grid.is_free(centre, stamp_radius) && ray(centre) {
        return SafeSearch::Found(point);
    }
    if reachable && let Some(g) = ground.as_ref() {
        let radius = probe.half.min(SAFE_SPHERE_RADIUS);
        // The centre is lifted by the radius, 0.5 (0x00AE70F8, 0x0073E451) and 1e-6 (0x00AE09B0, 0x0073E465).
        let height = radius + 0.5 + 1e-6;
        if !g.sphere_clear([x, y, snapped + height], radius, SAFE_SPHERE_MASK) {
            return SafeSearch::Stopped(point);
        }
    }
    // Half a cell (0x00AE70F8, 0x0073E4A8), the rings' step.
    if grid.cell * 0.5 <= 0.0 {
        return SafeSearch::Stopped(point);
    }
    // The reachable flag's line from the point as given (GetSafeLocation's `at`, 0x0073E5A0..0x0073E5A8) to each candidate on the
    // ground (0x0073E575), `IsSegmentClearExceptMover` 0x0067CFA0 with its creatures-excluded flag (the push at 0x0073E59D).
    let scene = crate::movement::ground::sight();
    let reach = |p: paragon_core::math::Vec2| {
        scene
            .as_ref()
            .is_none_or(|g| g.segment_clear_except_creatures([x, y, given_z], [p.x, p.y, grid.grid_height_at(p)])) // CALL 0x0073E575
    };
    let reach: Option<&dyn Fn(paragon_core::math::Vec2) -> bool> = reachable.then_some(&reach);
    match grid.get_safe_location_with(centre, min_radius, max_radius, stamp_radius, reach, &ray) {
        Some(found) => {
            let seed = grid.grid_height_at(found); // CALL 0x0073E675
            let z = ground.map_or(seed, |g| g.height([found.x, found.y, seed]));
            SafeSearch::Found(found.extend(z))
        }
        None => SafeSearch::Nothing,
    }
}

/// IsLocationSafe's ray at a candidate (DAOLib dev/PATHFINDING.md :61, :409, :415, 266466d, 0x0073DEA1..0x0073DF06 and 0x0067CFA0, mask 0x02011134): from
/// (x - s, y - s, z) to (x + s, y + s, z + 2 s), both ends lifted 0.500001 (0xB0DAA0), s the probe's half. The closest hit
/// alone decides: it passes when nothing is hit, or the closest is the mover's own controller (flag 0x10 and the mover's id,
/// 0x0067D0C9); the creatures' controllers, the mover's own among them, are tested here as capsules in the scene's order
/// (INFERRED: a creature shape's flags byte is 0x10 and its id is the creature's).
pub(crate) fn ray_clear(
    ground: Option<&crate::movement::ground::Ground>,
    probe: &paragon_core::world::placement::SafeProbe,
    at: [f32; 3],
) -> bool {
    const LIFT: f32 = paragon_core::world::placement::RAY_LIFT;
    let s = probe.half;
    let from = [at[0] - s, at[1] - s, at[2] + LIFT];
    let to = [at[0] + s, at[1] + s, at[2] + 2.0 * s + LIFT];
    let direction = Vec3::from_array(to) - Vec3::from_array(from);
    let reach = direction.length();
    let along = |c: paragon_core::world::placement::Placed| {
        crate::movement::ground::controller_geometry(c).raycast(from, direction.to_array(), reach)
    };
    // The closest hit alone decides (0x0067D0A9: the scene's closest-hit ray): the segment passes where nothing is hit, or
    // the hit has the controller flag 0x10 and the mover's id (0x0067D0C9, 0x0067D0D7), the mover's own controller.
    let level = ground.and_then(|g| g.segment_hit_distance(from, to));
    let others = probe.others.iter().filter_map(|&c| along(c)).min_by(f32::total_cmp);
    let mover = probe.mover.and_then(along);
    let blocked_by = [level, others].into_iter().flatten().min_by(f32::total_cmp);
    let passes = match (blocked_by, mover) {
        (None, _) => true,
        (Some(blocker), Some(own)) => own <= blocker,
        (Some(_), None) => false,
    };
    passes && probe.creatures_clear(Vec2::new(at[0], at[1]).core())
}

/// Part of `ScriptCommand::ISLOCATIONSAFE`: `ISLOCATIONSAFE`'s test (0x0065AF40 over `CCArea::IsLocationSafe` 0x0073DE70, creatureCheck 0): the grid's IsFree at the
/// spot with the path's radius 0.5 halved ([`WalkGrid::is_free_with`], no stamps), and the one ray ([`ray_clear`]) over the
/// level and the probe's controllers.
pub fn is_location_safe(grid: &WalkGrid, at: [f32; 3], probe: &paragon_core::world::placement::SafeProbe) -> bool {
    // `WalkGrid::is_location_safe_in`: IsFree at the half radius (0x0073DE94), then the one ray (0x0073DF06, [`ray_clear`]).
    let ground = crate::movement::ground::current();
    let scene = crate::movement::walkgrid::SceneOf(ground.as_ref());
    grid.is_location_safe_in(Some(&scene), paragon_core::math::Vec3::from_array(at), probe)
}

#[cfg(test)]
mod physics_tests {
    use super::*;
    use crate::vector::ToCore;

    #[test]
    fn safety_rays_meet_controllers_at_the_correct_height() {
        let controller = paragon_core::world::placement::Controller::new(1.7, 0.5);
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.3,
            others: vec![paragon_core::world::placement::Placed {
                controller,
                feet: Vec3::ZERO.core(),
            }],
            mover: None,
            discs: vec![],
            contact: Default::default(),
        };
        assert!(!ray_clear(None, &probe, [0.0; 3]));
        assert!(ray_clear(None, &probe, [2.0, 0.0, 0.0]));
        assert!(ray_clear(None, &probe, [0.0, 0.0, 3.0]));
        let point_probe = paragon_core::world::placement::SafeProbe { half: 0.0, ..probe };
        assert!(!ray_clear(None, &point_probe, [0.0; 3]));
    }

    /// Fixture: a test controller's cylinder height.
    const BODY_HEIGHT: f32 = 1.0;
    /// Fixture: its radius.
    const BODY_RADIUS: f32 = 0.1;
    /// Fixture: its centre's height over the feet.
    const BODY_ABOVE: f32 = 0.9;
    /// Fixture: the feet of the nearer of two controllers along the ray's diagonal.
    const NEAR_FEET: paragon_core::math::Vec3 = paragon_core::math::Vec3::new(-0.1, -0.1, 0.0);
    /// Fixture: the feet of the farther.
    const FAR_FEET: paragon_core::math::Vec3 = paragon_core::math::Vec3::new(0.25, 0.25, 0.0);
    /// Fixture: the probe's half size.
    const PROBE_HALF: f32 = 0.35;

    /// `IsSegmentClearExceptMover` 0x0067CFA0: the closest hit alone decides, and the mover's own controller is the one hit
    /// that passes (the flag test 0x0067D0C9 and the id test 0x0067D0D7), wherever the others stand behind it.
    #[test]
    fn is_segment_clear_except_mover_lets_only_the_closest_hit_decide() {
        let body = |feet| paragon_core::world::placement::Placed {
            controller: paragon_core::world::placement::Controller {
                radius: BODY_RADIUS,
                height: BODY_HEIGHT,
                above: BODY_ABOVE,
            },
            feet,
        };
        let probe = |mover: Option<paragon_core::math::Vec3>, other: Option<paragon_core::math::Vec3>| {
            paragon_core::world::placement::SafeProbe {
                half: PROBE_HALF,
                others: other.map(body).into_iter().collect(),
                mover: mover.map(body),
                ..Default::default()
            }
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
    /// Fixture: a ball on the footprint's diagonal ahead of the near controller (the ray at x = y = -0.25 is at z 0.6).
    const BALL_BEFORE: [f32; 3] = [-0.25, -0.25, 0.6];
    /// Fixture: a ball on the diagonal behind both controllers (the ray at x = y = 0.25 is at z 1.1).
    const BALL_BEHIND: [f32; 3] = [0.25, 0.25, 1.1];

    /// `IsSegmentClearExceptMover` 0x0067CFA0 with the flag clear, as IsLocationSafe casts it: the level's shapes and the
    /// controllers are one closest-hit ray (0x0067D0A9). A level shape behind the mover's own controller lets it pass
    /// (0x0067D0C4..0x0067D0D7); one ahead of it, or with no mover hit, blocks it.
    #[test]
    fn is_segment_clear_except_mover_weighs_the_level_against_the_mover() {
        let ball = |at: [f32; 3]| {
            let g = crate::movement::ground::Ground::empty();
            let added = g.add_trees(&[daolib_sys::TreeActor {
                objects: std::sync::Arc::new(vec![daolib_sys::TreeObject {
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
        let probe = |mover: Option<paragon_core::math::Vec3>| paragon_core::world::placement::SafeProbe {
            half: PROBE_HALF,
            mover: mover.map(|feet| paragon_core::world::placement::Placed {
                controller: paragon_core::world::placement::Controller {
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
            ray_clear(Some(&behind), &probe(Some(NEAR_FEET)), at),
            "the mover first, the level behind"
        );
        assert!(
            !ray_clear(Some(&before), &probe(Some(NEAR_FEET)), at),
            "the level first, the mover behind"
        );
        let empty = crate::movement::ground::Ground::empty();
        assert!(ray_clear(Some(&empty), &probe(None), at), "nothing is hit");
    }

    /// `CCArea::IsLocationSafe` 0x0073DE70 with a scene: the footprint ray passing (0x0073DF0D), creatureCheck's discs still
    /// decide (0x0073DF0F..0x0073DF49, `IsSegmentClearOfCreatures` 0x0073D780): a disc on the footprint's xy segment answers
    /// 0 though nothing is hit, and one off it does not.
    #[test]
    fn is_location_safe_tests_creature_checks_discs_after_a_clear_ray() {
        let empty = crate::movement::ground::Ground::empty();
        let probe = |centre: paragon_core::math::Vec2| paragon_core::world::placement::SafeProbe {
            half: PROBE_HALF,
            discs: vec![paragon_core::world::placement::Disc {
                id: 1,
                centre,
                radius: BODY_RADIUS,
            }],
            ..Default::default()
        };
        let at = [0.0; 3];
        let on = paragon_core::math::Vec2::new(0.0, 0.0);
        let off = paragon_core::math::Vec2::new(3.0, -3.0);
        assert!(!ray_clear(Some(&empty), &probe(on), at), "a disc on the footprint");
        assert!(ray_clear(Some(&empty), &probe(off), at), "a disc off it");
    }
}

#[cfg(test)]
mod safe_location_tests {
    use super::*;

    /// `GetSafeLocation` 0x0073E370 as GETSAFELOCATION asks it: a safe point is the answer as it stands (0x0073E3E5), a blocked
    /// one gets the first safe ring point, and when none is within reach, nothing (the rings end 0x0073E750).
    #[test]
    fn get_safe_location_answers_the_point_a_ring_point_or_nothing() {
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.5,
            ..Default::default()
        };
        let mut g = crate::movement::walkgrid::tests::test_grid(vec![0u8; 400], 20);
        let at = g.centre(10, 10);
        // Not reachable: the grid's sight from the point would cross the box to any candidate.
        let search = |g: &WalkGrid, reach: f32| get_safe_location(g, at.to_array(), reach, 0.5, false, &probe);
        // The point itself; its z is the ground's, which another test's level may be giving, so the plane alone is compared.
        let SafeSearch::Found(own) = search(&g, 20.0) else {
            panic!("a safe point is found");
        };
        assert_eq!((own.x, own.y), (at.x, at.y));
        for r in 8..=12 {
            for c in 8..=12 {
                g.set_kind(r, c, 8);
            }
        }
        let SafeSearch::Found(spot) = search(&g, 20.0) else {
            panic!("free ground lies past the box");
        };
        assert!(g.is_free(spot.xy(), 0.5));
        assert_ne!((spot.x, spot.y), (at.x, at.y));
        assert_eq!(search(&g, 1.0), SafeSearch::Nothing);
    }

    /// Fixture: a z no level's ground is at.
    const GIVEN_Z: f32 = 7.0;

    /// With snap clear GetSafeLocation takes no `GetGroundHeight` (the `JZ` at 0x0073E3B6): a safe point is the answer with
    /// the z it was given (0x0073E7CB).
    #[test]
    fn get_safe_location_0x0073e370_without_snap_keeps_the_given_z() {
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.5,
            ..Default::default()
        };
        let g = crate::movement::walkgrid::tests::test_grid(vec![0u8; 400], 20);
        let at = g.centre(10, 10);
        let given = [at.x, at.y, GIVEN_Z];
        if crate::movement::ground::current().is_some() {
            // Another test's level is loaded: its shapes would be in IsLocationSafe's ray.
            return;
        }
        assert_eq!(
            get_safe_location_from(&g, given, 0.0, 20.0, 0.5, false, false, &probe),
            SafeSearch::Found(paragon_core::math::Vec3::from_array(given))
        );
    }

    /// A step (half a cell) of 0 stops GetSafeLocation before the rings with answer 0 and the point as out (0x0073E4BC..0x0073E4D9):
    /// `Stopped`, not `Nothing`.
    #[test]
    fn get_safe_location_0x0073e370_with_no_step_stops_at_the_point() {
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.5,
            ..Default::default()
        };
        let mut g = crate::movement::walkgrid::tests::test_grid(vec![0u8; 400], 20);
        let at = g.centre(10, 10);
        g.cell = 0.0;
        let given = [at.x, at.y, GIVEN_Z];
        // A minimum radius skips the point's own test, so the search reaches the step's.
        assert_eq!(
            get_safe_location_from(&g, given, 0.5, 20.0, 0.5, false, false, &probe),
            SafeSearch::Stopped(paragon_core::math::Vec3::from_array(given))
        );
    }

    /// The reachable flag's sphere is tested only where the physics world exists (0x0073E3F5..0x0073E407): with none, a
    /// blocked point under the flag goes on to the rings and is given a ring point.
    #[test]
    fn get_safe_location_0x0073e370_with_no_physics_world_searches_the_rings_under_the_reachable_flag() {
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.5,
            ..Default::default()
        };
        let mut g = crate::movement::walkgrid::tests::test_grid(vec![0u8; 400], 20);
        let at = g.centre(10, 10);
        g.set_kind(10, 10, 8);
        if crate::movement::ground::current().is_some() {
            // Another test's level is loaded: its world would be the one the sphere is tested in.
            return;
        }
        let SafeSearch::Found(spot) = get_safe_location_from(&g, at.to_array(), 0.0, 20.0, 0.5, true, false, &probe)
        else {
            panic!("no world, no sphere: the rings are searched");
        };
        assert_ne!((spot.x, spot.y), (at.x, at.y));
        assert!(g.is_free(spot.xy(), 0.5));
    }
}
