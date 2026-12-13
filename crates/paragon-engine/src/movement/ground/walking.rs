//! Ground heights, capsule movement, and walk-segment queries.

use super::queries::{REACH, SOUND_RAY_HITS};
use super::{Ground, SIGHT_MASK};
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_assets::Hit;
use paragon_core::ai::movement::controller;
use paragon_core::ai::pathfinding::placement::walk_segment;
use paragon_core::input::pick::NONWALKABLE;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::physics::physics_scene::raycast_all_segment_casts;
use std::cell::RefCell;

pub(super) const WALKABLE: u32 = 0x0200_0000;
/// GroundHeight's first ray starts this far above the input z, its second this far; both go down
/// without end (FLT_MAX in the engine; far below any level here).
pub(super) const LIFT: f32 = 3.0;
pub(super) const RAY2_LIFT: f32 = 100.0;
/// The most hits ray 2 of GroundHeight keeps (the engine's vector is unbounded; a ray down through a level meets few).
const RAY2_HITS: usize = SOUND_RAY_HITS;
/// The mask of the creature's capsule controller's moves.
pub(super) const WALK_MASK: u32 = controller::MOVE_MASK;

const STEP_OFFSET: f32 = 0.5;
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
        self.first_hit([x, y, z + LIFT], [x, y, z - REACH], SIGHT_MASK)
            .is_none()
            .then_some(floor)
    }

    /// The ground under a point: GroundHeight, the input z where nothing is met.
    pub fn height(&self, at: [f32; 3]) -> f32 {
        self.ground_height(at).map_or(at[2], |h| h.point[2])
    }

    /// `Actor::TraceGroundHeight` (0x007D8EB0), a cutscene actor's ray: from `range` above the point straight down to
    /// -[`REACH`] (the constant 0xC7C35000, -100000.0, 0x007D8EB0), every hit under mask 0x24 (the scene's slot 0x20
    /// call at 0x007D8F3A, PUSH 0x24), and the highest hit without the ignore flag (bit 24, [`NONWALKABLE`]; core's
    /// `trace_ground_height`), none where nothing qualifies.
    pub fn trace_ground_height(&self, at: [f32; 3], range: f32) -> Option<f32> {
        let c = self.0.collision.read().ok()?;
        let [x, y, z] = at;
        c.cast_all([x, y, z + range], [x, y, -REACH], SIGHT_MASK, RAY2_HITS)
            .into_iter()
            .filter(|h| h.bits0 & NONWALKABLE == 0)
            .map(|h| h.point[2])
            .reduce(f32::max)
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
    /// from z + 100 m down, every hit, the one nearest the input z that is not Nonwalkable. Ray 2 is what
    /// brings a creature put below the ground back onto it (lib-agent-2, #72).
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
        // absent.
        let (from, to) = down(at[2] + RAY2_LIFT);
        // One hit a shape, where the ray enters it, as the SDK's all-shapes ray reports: a solid's far face, which the
        // shim's stepping ray also meets, is no hit of the game's (a box above the point answered its underside).
        c.cast_all_front(from, to, SIGHT_MASK, RAY2_HITS)
            .into_iter()
            .filter(|h| h.bits0 & NONWALKABLE == 0)
            .min_by(|a, b| (a.point[2] - at[2]).abs().total_cmp(&(b.point[2] - at[2]).abs()))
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
            let top = z + STEP_OFFSET + piece * SLOPE_TAN;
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
        let mut movement = paragon_assets::ControllerMove {
            centre: [feet[0], feet[1], feet[2] + capsule.above],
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

    /// `CCArea::WalkLine` (0x00685920; DAOLib dev/PATHFINDING.md section 1): the segment from `from` to `to` and its
    /// two parallels half of `radius` to either side, each tested by 0x00685790; clear only where all three are, the
    /// first that fails ending it. RequestPath's last fallback (0x0073EEFF) gives the stamp radius max(0.6 x
    /// PersonalSpace, 0.1) (the controller's +4: the sides about 0.3 x PersonalSpace out) and the lift
    /// [`WALK_SEGMENT_LIFT`](paragon_core::ai::pathfinding::placement::WALK_SEGMENT_LIFT); `UpdateController`'s move of
    /// a creature with no controller (0x006B6880) its appearance's radius and its height. The side offset is the
    /// flattened direction made unit (`Vector4::Normalized` 0x00451A30) turned to (-dy, dx), times `radius`, divided by
    /// 2.0 (0x004D47E0 with 0x00AE1998).
    ///
    /// A segment is `CCArea::WalkSegment`'s ([`walk_segment`], 0x00685790) raised by `lift`, WalkLine's fourth
    /// argument, and climbing `clearance` at most, the area grid's (`GetGridClearance` 0x0067C950). This scene gives it
    /// its two answers: GroundHeight (0x00685430, [`Ground::ground_height`]) and the cast of 0x006851D0,
    /// `RaycastAllSegment` (PhysicsScene slot 6, 0x0082E420) under the groups filter AND 0x24 (0x00828400), the level's
    /// static geometry and the placeables (a shut door's shapes; an open one's are Items only, DAOLib
    /// dev/COLLISION.md), as the eye-to-eye ray's: any hit answers 0 and fails it, and a segment too short to cast
    /// ([`raycast_all_segment_casts`]) meets nothing.
    pub fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool {
        let side = {
            let CoreVec3 { x, y, .. } = Vec3::new(to.x - from.x, to.y - from.y, 0.0).core().normalized();
            // Divided by the 2.0 at 0x00AE1998 (0x004D47E0).
            Vec2::new(x, y).perp() * radius / 2.0
        };
        [Vec2::ZERO, side, -side].into_iter().all(|o| {
            walk_segment(
                (from + o.extend(0.0)).to_array(),
                (to + o.extend(0.0)).to_array(),
                lift,
                clearance,
                |at| self.ground_height(at).map(|h| h.point[2]),
                |start, end| {
                    self.0.collision.read().is_ok_and(|c| {
                        !raycast_all_segment_casts(start, end) || c.cast(start, end, SIGHT_MASK).is_none()
                    })
                },
            )
        })
    }
}
