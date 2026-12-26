//! Ground heights, capsule movement, and walk-segment queries.

use super::queries::REACH;
use super::{Ground, SIGHT_MASK};
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_assets::Hit;
use paragon_core::ai::movement::controller;
use paragon_core::ai::pathfinding::placement::walk_line;
use paragon_core::conversation::cutscene::actor::trace_ground_height;
use paragon_core::input::pick::NONWALKABLE;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::physics::physics_scene::raycast_all_segment_casts;
use std::cell::RefCell;

pub(super) const WALKABLE: u32 = 0x0200_0000;
/// GroundHeight's first ray starts this far above the input z, its second this far; both go down
/// without end (FLT_MAX in the engine; far below any level here).
pub(super) const LIFT: f32 = 3.0;
pub(super) const RAY2_LIFT: f32 = 100.0;
/// How far from the input z ray 2's hit may lie at most: the scan's first best distance, the float 65505 (0x00685430).
const RAY2_REACH: f32 = 65505.0;
/// The mask of the creature's capsule controller's moves.
pub(super) const WALK_MASK: u32 = controller::MOVE_MASK;

const FALL: f32 = 9.81;
/// The controller's slope limit, 60 degrees (0x008E6020, read as a cosine; lib-agent-2): a capsule
/// moved a horizontal distance d climbs a slope it may stand on by up to d * tan 60.
const SLOPE_TAN: f32 = 1.732_050_8;
/// The longest horizontal piece a step is cut into, so the climb a piece allows stays near the
/// capsule's own (a long step, at a slow frame or a fast run, would otherwise reach a floor
/// overhead, or lose the one it climbs).
const SUBSTEP: f32 = 0.25;

thread_local! {
    // The native controller takes packed capsules and uses the slice only during the call.
    static CONTROLLER_OBSTACLES: RefCell<Vec<[f32; 5]>> = const { RefCell::new(Vec::new()) };
}

impl Ground {
    /// An interior floor missed from below by the short ground ray. Only recover
    /// a buried spawn when both the walk and static geometry masks agree and
    /// there is no lower support. A bridge above a valid position must stay above it.
    pub(crate) fn buried_spawn_floor(&self, at: [f32; 3]) -> Option<f32> {
        let hit = self.ground_height(at)?;
        let [x, y, z] = at;
        let floor = hit.point[2];
        if floor <= z + LIFT || hit.bits0 & WALKABLE == 0 || hit.bits0 & 0x20 == 0 {
            return None;
        }
        self.first_cast([x, y, z + LIFT], [x, y, z - REACH], SIGHT_MASK)
            .is_none()
            .then_some(floor)
    }

    /// The ground under a point: GroundHeight, the input z where nothing is met.
    pub fn height(&self, at: [f32; 3]) -> f32 {
        self.ground_height(at).map_or(at[2], |h| h.point[2])
    }

    /// Part of `Actor::TraceGroundHeight` (0x007D8EB0), a cutscene actor's ray: from `range` above the point straight
    /// down to -[`REACH`] (the constant 0xC7C35000, -100000.0), every hit under mask 0x24 (the scene's slot 0x20 call at
    /// 0x007D8F3A, PUSH 0x24), each with its ignore flag (bit 24, [`NONWALKABLE`]), handed to core's
    /// `trace_ground_height`. Slot 0x20 is `PhysicsScene::RaycastAllRay` (0x0082E830), whose report
    /// (`RaycastReportRay::onHit` 0x00829900) keeps a shape with no user record too.
    pub fn cut_ground_height(&self, at: [f32; 3], range: f32) -> Option<f32> {
        let c = self.0.collision.read().ok()?;
        let [x, y, z] = at;
        let hits = c.cast_all_ray([x, y, z + range], [x, y, -REACH], SIGHT_MASK, usize::MAX);
        trace_ground_height(hits.into_iter().map(|h| (h.point[2], h.bits0 & NONWALKABLE != 0)))
    }

    /// Runs `f` with a shared read guard on the level's PhysX collision scene (for batched ray queries
    /// such as dynamic irradiance probe updates without re-acquiring the lock per ray).
    pub fn with_collision<R>(&self, f: impl FnOnce(&paragon_assets::Collision) -> R) -> Option<R> {
        let c = self.0.collision.read().ok()?;
        Some(f(&c))
    }

    /// GroundHeight's hit (its height and normal), none where nothing is met (the engine's hit flag clear).
    /// DAOLib dev/PATHFINDING.md's GroundHeight block, 0x00685430: ray 1 from z + 3 m straight down,
    /// unbounded, mask 0x24 in a chunked area (its hit not Nonwalkable) or 0x02000000; on a miss, ray 2
    /// from z + 100 m down, every hit, the one strictly nearest the input z, and nearer than [`RAY2_REACH`], that is not
    /// Nonwalkable. Ray 2 is what brings a creature put below the ground back onto it (lib-agent-2, #72).
    pub fn ground_height(&self, at: [f32; 3]) -> Option<Hit> {
        let c = self.0.collision.read().ok()?;
        let down = |top: f32| ([at[0], at[1], top], [at[0], at[1], top - REACH]);
        let (from, to) = down(at[2] + LIFT);
        // Ray 1: mask 0x24 and a hit that is not Nonwalkable in a chunked area (0x00685561, 0x0068558B); mask
        // 0x02000000 and any hit, Nonwalkable bit or not, in the others (0x006855AF).
        let ray1 = if self.0.chunked {
            c.cast(from, to, SIGHT_MASK).filter(|h| h.bits0 & NONWALKABLE == 0)
        } else {
            c.cast(from, to, WALKABLE)
        };
        if ray1.is_some() {
            return ray1;
        }
        // Ray 2 casts under 0x24 in every area (0x006855D9: PUSH 0x24), where the others' walkable shapes may be
        // absent. It is `PhysicsScene::RaycastAllRay` (0x0082E830), whose report (`RaycastReportRay::onHit`
        // 0x00829900) keeps a shape with no user record too.
        let (from, to) = down(at[2] + RAY2_LIFT);
        c.cast_all_ray(from, to, SIGHT_MASK, usize::MAX)
            .into_iter()
            .filter(|h| h.bits0 & NONWALKABLE == 0)
            .fold((None, RAY2_REACH), |(best, reach), h| {
                let off = (at[2] - h.point[2]).abs();
                if off < reach { (Some(h), off) } else { (best, reach) }
            })
            .0
    }

    /// The floor under a walker outside the script world at `from` (see the module): the first hit of a ray from 0.5 m
    /// above its z down 9.81 m + 0.5 m, mask 0x2011134; the z kept on a miss. The step from `from` (x, y, z) to `to`
    /// (x, y) is taken in pieces of at most [`SUBSTEP`], each ray starting the step offset plus the piece's length
    /// times tan 60 above the z so far: what a capsule sliding up a slope it may stand on, or stepping up 0.5 m, rises
    /// by. A ray from 0.5 m alone lost a floor that rose faster than that within one step, and the creature walked on
    /// under the ground for good (#72, Ostagar's tower ramp). A scripted creature walks by its controller instead
    /// ([`Ground::controller_step`]).
    pub fn walk_height(&self, from: [f32; 3], to: [f32; 2]) -> f32 {
        let Ok(c) = self.0.collision.read() else { return from[2] };
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let length = dx.hypot(dy);
        let pieces = (length / SUBSTEP).ceil().max(1.0);
        let piece = length / pieces;
        let mut z = from[2];
        for i in 1..=pieces as u32 {
            let t = i as f32 / pieces;
            let (x, y) = (from[0] + dx * t, from[1] + dy * t);
            let top = z + controller::STEP_OFFSET + piece * SLOPE_TAN;
            if let Some(hit) = c.cast([x, y, top], [x, y, z - FALL], WALK_MASK) {
                z = hit.point[2];
            }
        }
        z
    }

    /// One frame of a walking creature's controller (0x006B6880 then 0x006B2220): its capsule (0x006B1ED0's, `capsule`)
    /// from the feet at `feet` toward `to`, by [`controller::displacement`] and PhysX 5's `PxController::move` (the
    /// exe's PhysX 2.8 controller's counterpart, native/physx_queries.cpp), through the level's shapes and the
    /// placeables' that are on under the move's groups 0x2011134, the other creatures' controllers (`others`: each
    /// one's feet and capsule) its obstacles (PhysX's `Controller::move` takes every other controller its filter keeps
    /// as a capsule of its own radius and height; the game's filter is the interaction flag, DAOLib
    /// dev/PATHFINDING.md). The ground's normal under the creature, which the slide reads, is GroundHeight's there (the
    /// cached ground 0x006954C0); level where nothing is met (RefreshGroundCache sets the cache's normal to (0, 0, 1)
    /// at 0x006954D6..0x006954F1 before the call, and GroundHeight copies the normal out only after a hit, 0x00685480
    /// and 0x00685493 leaving without it).
    ///
    /// The feet answered are the capsule's centre less `capsule.above`, so the creature's own move hands in the
    /// capsule as core's `ControllerState::controller_for_move` has it: for one held shorter than the creature's own,
    /// 0x006B2220 raises the place read back by half of what the height lacks (0x006B2279..0x006B229E), which core
    /// takes off `above`. The capsule as the overlap tests place it (`ControllerState::controller`) would leave such a
    /// creature that much under the floor.
    pub fn controller_step(
        &self,
        feet: [f32; 3],
        to: [f32; 2],
        capsule: paragon_core::world::placement::Controller,
        others: &[(CoreVec3, paragon_core::world::placement::Controller)],
        slide: &mut controller::Slide,
        dt: f32,
    ) -> controller::Stepped {
        let normal = self.ground_height(feet).map_or([0.0, 0.0, 1.0], |h| h.normal);
        self.controller_step_with_normal(feet, to, capsule, others, slide, normal, dt)
    }

    /// Same as [`Self::controller_step`] using a ground normal already sampled at `feet` (avoiding a duplicate
    /// `ground_height` raycast when `walk` has already sampled the ground normal).
    #[allow(clippy::too_many_arguments)]
    pub fn controller_step_with_normal(
        &self,
        feet: [f32; 3],
        to: [f32; 2],
        capsule: paragon_core::world::placement::Controller,
        others: &[(CoreVec3, paragon_core::world::placement::Controller)],
        slide: &mut controller::Slide,
        normal: [f32; 3],
        dt: f32,
    ) -> controller::Stepped {
        let way = controller::displacement(
            CoreVec3::from_array(feet),
            paragon_core::math::Vec2::from_array(to),
            CoreVec3::from_array(normal),
            slide,
            dt,
        );
        let start = controller::start_height(feet[2], way, || self.height(feet));
        let mut movement = paragon_assets::ControllerMove {
            centre: [feet[0], feet[1], start + capsule.above],
            radius: capsule.radius,
            height: capsule.height,
            motion: way.to_array(),
            step_offset: controller::STEP_OFFSET,
            contact_offset: controller::SKIN,
            slope_limit: controller::SLOPE_LIMIT,
            min_distance: controller::MIN_DIST,
            elapsed: dt,
            mask: WALK_MASK,
        };
        let moved = self.0.collision.write().ok().and_then(|mut c| {
            let result = CONTROLLER_OBSTACLES.with_borrow_mut(|packed| {
                packed.clear();
                packed.extend(
                    others
                        .iter()
                        .map(|(f, k)| [f.x, f.y, f.z + k.above - k.height * 0.5, k.height, k.radius]),
                );
                c.move_controller(movement, packed).and_then(|first| {
                    // The game's outer wrapper retries from the start without stepping after an overhead hit
                    // (0x006B6A98..0x006B6B05). The SDK handles all collide/slide/step passes inside each move.
                    match controller::retry_step_offset(controller::Flags::from_bits(first.flags)) {
                        Some(step_offset) => {
                            movement.step_offset = step_offset;
                            c.move_controller(movement, packed)
                        }
                        None => Ok(first),
                    }
                })
            });
            result.inspect_err(|e| error!("PhysX controller move: {e}")).ok()
        });
        moved.map_or(
            controller::Stepped {
                feet: CoreVec3::from_array(feet),
                grounded: true,
                flags: controller::Flags::default(),
            },
            |m| {
                let flags = controller::Flags::from_bits(m.flags);
                controller::Stepped {
                    feet: Vec3::new(m.centre[0], m.centre[1], m.centre[2] - capsule.above).core(),
                    grounded: flags.down,
                    flags,
                }
            },
        )
    }

    /// The overlap query of SetPosition's snap (0x006B1600, `OverlapCapsule` 0x0082EC20, mask 0x02011134, DAOLib #233):
    /// a creature's vertical capsule against the level's shapes and the placeables' that are on. Boxes, spheres and
    /// capsules are solid in core's test, so a creature wholly inside a crate overlaps it. The creatures' controllers
    /// (the mask's 0x10) are not in the scene: paragon-core's `placement.rs` tests those.
    pub fn overlaps_capsule(&self, feet: [f32; 3], radius: f32, height: f32, above: f32) -> bool {
        self.0
            .collision
            .read()
            .is_ok_and(|c| c.overlaps_capsule(feet, radius, height, above, WALK_MASK))
    }

    /// The overlap query of the controller's growth (`CCCreature::UpdateControllerExtents` 0x006B11D0, `OverlapCapsule`
    /// 0x0082EC20 under paragon-core's `EXTENTS_MASK`, 0x11024): the capsule against the level's shapes and the
    /// placeables' that are on. The creatures' controllers are not in the mask, and the creature's own shapes, which
    /// the exe leaves out by its id, are not in this scene.
    pub fn controller_extents_overlap(&self, feet: [f32; 3], radius: f32, height: f32, above: f32) -> bool {
        self.0.collision.read().is_ok_and(|c| {
            c.overlaps_capsule(
                feet,
                radius,
                height,
                above,
                paragon_core::world::placement::EXTENTS_MASK,
            )
        })
    }

    /// Supply ground heights and the static geometry and placeable ray to the grid's three-segment walk.
    pub fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool {
        walk_line(
            from.core(),
            to.core(),
            radius,
            lift,
            clearance,
            |at| self.ground_height(at).map(|h| h.point[2]),
            |start, end| {
                self.0.collision.read().is_ok_and(|c| {
                    !raycast_all_segment_casts(start, end) || c.cast_all(start, end, SIGHT_MASK, 1).is_empty()
                })
            },
        )
    }
}

#[cfg(test)]
mod ray_and_step_tests {
    use super::super::Ground;
    use paragon_core::ai::movement::controller;
    use paragon_core::world::creature::records::Extents;
    use paragon_core::world::placement::Controller;

    /// Fixture: the half-extent of the level's one box, which stands about the origin.
    const BOX_HALF: f32 = 1.0;

    /// A scene of a level's static physics with the one actor `actor`, framed as the game's `.opf`: the total
    /// length, the XML's length, the XML, no actor records and no shape records.
    fn level(actor: &str) -> Ground {
        let xml = format!(
            r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103"><NxSceneDesc>{actor}
            </NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#
        );
        let mut bytes = ((xml.len() + 16) as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
        bytes.extend_from_slice(xml.as_bytes());
        bytes.extend_from_slice(&[0; 8]);
        let ground = Ground::empty();
        let shapes = ground.0.collision.write().unwrap().add_level(&bytes).unwrap();
        assert_eq!(shapes, 1, "fixture: the actor's one box");
        ground
    }

    /// A level of one box of static geometry (groups bit 0x20) whose shape has no user record: its token in the
    /// actor's `userProperties` is -1, which `UserDataEncoder::NXU_notifyActor` (0x0082A6F0) leaves with a null
    /// userData.
    fn level_with_a_recordless_box() -> Ground {
        level(
            r#"<NxActorDesc hasBody="false" userProperties="-1,-1">
            <NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc><NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>
            </NxActorDesc>"#,
        )
    }

    /// GroundHeight's second ray shall meet a shape with no user record. [CCArea::GroundHeight 0x00685430: ray 2 is
    /// PhysicsScene::RaycastAllRay 0x0082E830, whose RaycastReportRay::onHit 0x00829900 reads no userData; the
    /// segment report's RaycastReportAll::onHit 0x00828400 does and passes such a shape over]
    #[test]
    fn ground_height_ray_2_meets_a_shape_with_no_user_record() {
        let ground = level_with_a_recordless_box();
        let (from, to) = ([0.0, 0.0, 5.0], [0.0, 0.0, -5.0]);
        let segment = ground.with_collision(|c| c.cast_all(from, to, super::SIGHT_MASK, 8).len());
        assert_eq!(segment, Some(0), "fixture: the segment report passes the box over");
        // Ray 1 starts 3 m over a point far under the box and meets nothing, so ray 2 answers.
        let hit = ground
            .ground_height([0.0, 0.0, -50.0])
            .expect("ray 2 meets the box from above");
        assert!((hit.point[2] - BOX_HALF).abs() < 1e-3, "{hit:?}");
    }

    /// A cutscene actor's ground ray shall meet a shape with no user record. [Actor::TraceGroundHeight 0x007D8EB0:
    /// the scene's slot 0x20, PhysicsScene::RaycastAllRay 0x0082E830]
    #[test]
    fn trace_ground_height_meets_a_shape_with_no_user_record() {
        let ground = level_with_a_recordless_box();
        let height = ground
            .cut_ground_height([0.0, 0.0, 0.0], 5.0)
            .expect("the box under the ray's start");
        assert!((height - BOX_HALF).abs() < 1e-3, "{height}");
    }

    /// A level whose floor is a box of static geometry 40 m square about the origin, its top at z 0.
    fn floor() -> Ground {
        level(
            r#"<NxActorDesc hasBody="false"><NxBoxShapeDesc dimensions="20 20 0.5"><NxShapeDesc>
            <localPose>1 0 0 0 1 0 0 0 1 0 0 -0.5</localPose><NxGroupsMask bits0="32"/>
            </NxShapeDesc></NxBoxShapeDesc></NxActorDesc>"#,
        )
    }

    /// While a creature's capsule is held shorter than its own, a move over level ground shall leave the creature
    /// standing where its whole capsule leaves it, not under the floor by half of what the height lacks.
    /// [CCCreature::SyncPositionFromController 0x006B2220: the controller's z less +0x784, plus half the height's
    /// difference, 0x006B2258..0x006B229E]
    #[test]
    fn a_capsule_held_short_leaves_its_creature_on_the_floor() {
        const FRAME: f32 = 1.0 / 30.0;
        let ground = floor();
        // A creature 1.5 tall with a personal space of 0.5: radius 0.3, cylinder 0.7, centre 0.75 over the feet.
        let own = Controller::new(1.5, 0.5);
        let held = Extents {
            radius: own.radius,
            height: 0.2,
        };
        let lack = (own.height - held.height) * 0.5;
        let step = |capsule: Controller| {
            let mut slide = controller::Slide::default();
            let stepped = ground.controller_step([0.0; 3], [0.1, 0.0], capsule, &[], &mut slide, FRAME);
            assert!(stepped.grounded, "fixture: the capsule lands on the floor: {stepped:?}");
            stepped.feet.z
        };
        let whole = step(own);
        let moved = step(own.with_extents_for_move(held));
        assert!((moved - whole).abs() < 0.01, "held short {moved}, whole {whole}");
        // The capsule as the overlap tests place it reads the creature back under the floor.
        let placed = step(own.with_extents(held));
        assert!(
            (moved - placed - lack).abs() < 0.01,
            "{moved} over {placed}, lack {lack}"
        );
    }
}
