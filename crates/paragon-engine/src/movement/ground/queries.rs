//! Ray casts, sweeps, overlaps, picking, and sight queries.

use super::Ground;
use super::walking::WALK_MASK;
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_assets::{Geometry, Hit};
use paragon_core::input::pick::SELECTION;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::physics::physics_scene::raycast_all_segment_casts;
use paragon_core::world::placement::Controller;
use std::collections::HashSet;

/// The mask 0x0067CFA0 casts under for any flag but 0 (0x0067CFF0..0x0067D03A, DAOLib dev/PATHFINDING.md :636;
/// 0x0067D038 leaves ECX at it for a nonzero flag: 0x2011134 less the creature controllers' 0x10).
pub(super) const SAFE_FLAG_MASK: u32 = 0x0201_1124;
/// The mask of the eye-to-eye ray: placeables and static geometry.
pub const SIGHT_MASK: u32 = 0x24;
/// The cursor's ray (`GameModeExplore::CastCursorRay` 0x0070B590): `World::Raycast` (0x006497A0) with mask 0x2607 and
/// its selection-volume flag, which ORs in 0x20000 (0x00649841) before the scene's `RaycastAllRay` (0x0082E830, the
/// AND filter of DAOLib dev/COLLISION.md section 1: a shape is met when its bits0 shares a bit with the mask).
pub const CURSOR_MASK: u32 = 0x2607 | SELECTION;
/// The most shapes `RaycastObjectIds`' ray keeps (the engine's vector is unbounded; a bolt's step through a level meets
/// few).
const OBJECT_IDS_HITS: usize = SOUND_RAY_HITS;
/// The most hits the cursor's ray keeps (CastCursorRay's 0x20).
pub(crate) const CURSOR_HITS: usize = 32;
/// The most shapes a sound's ray keeps (the engine's vector is unbounded; a ray through a level meets few).
pub(super) const SOUND_RAY_HITS: usize = 64;
/// What a physics particle lands on: the mask a splat's own probes take (0x20: SpawnSplat 0x005405E0, both queries,
/// `push 0x20` at 0x00540ada). For the particle's actor: its shape has +0xD0 = 0x40 and +0xD4 = 6 or 1 (both inferred,
/// render-42's reading of 0x00551908), as `PhysicsSpriteParticle::CreatePhysicsActor` (0x00554080) makes it: +0xD0 =
/// 0x40 at 0x00554121, +0xD4 = 6 when the emitter's +0x20C is 1, else 1 (0x00554131..0x00554153), and what group 0x40
/// means, whether drops hit creatures, is still to be read in the exe.
const PARTICLE_MASK: u32 = 0x20;

/// How far a splat's ray goes down: unbounded as read; this is the level's depth at most.
const SPLAT_RAY: f32 = 1000.0;
pub(super) const REACH: f32 = 100_000.0;

// Keep the owned-set signature available even though the frame system uses caller-owned scratch.
const _: fn(&Ground, Controller, [f32; 3], f32, &dyn Fn(u32) -> bool) -> HashSet<(u32, u32)> = Ground::box_overlaps;

/// A controller's posed capsule for stateless PhysX queries (0x006B1600, DAOLib dev/COLLISION.md section 5).
pub fn controller_geometry(placed: paragon_core::world::placement::Placed) -> Geometry {
    let c = placed.controller;
    let CoreVec3 { x, y, z } = placed.feet;
    let mid = z + c.above;
    Geometry::Capsule {
        a: [x, y, mid - c.height * 0.5],
        b: [x, y, mid + c.height * 0.5],
        radius: c.radius,
    }
}

/// A placeable shape contact found by [`Ground::placeable_contacts_into`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlaceableContact {
    pub(crate) owner: u32,
    pub(crate) shape: paragon_core::game::traps::PlaceableShape,
    pub(crate) velocity: [f32; 3],
}

impl Ground {
    /// The boxes of the placeables `wanted` names that a creature's capsule at `feet` overlaps, each grown by `margin`
    /// on every half extent, as (script object, box number) pairs: the two shapes the trigger report pairs with a
    /// controller (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0, paragon_core's `traps`), a placeable's own boxes with
    /// no margin and their trigger twins with `TRIGGER_MARGIN` (`PhysicsActor::CreateTriggerShapes` 0x00820120,
    /// `MakeTriggerBoxShapeDesc` 0x0081C9B0: the box at its pose, its half extents grown). A box counts where the mask
    /// its shapes hold now has `PLACEABLE_MASK`: the one `SetCollisionBlocking` (0x0074D350) last wrote over every
    /// shape of the placeable, twins included, else the box's own (`PhysicsActor::SetGroupsMask` 0x0081E5F0), so an
    /// open door or a removed dead placeable (Items alone) is met by no report; and only while the placeable's shapes
    /// are in the scene. The capsule is the creature's vertical one about its controller's centre. Boxes only: a
    /// placeable's spheres, capsules and meshes, which the report's first half also meets, are not asked (the twins are
    /// boxes alone).
    pub fn box_overlaps(
        &self,
        capsule: Controller,
        feet: [f32; 3],
        margin: f32,
        wanted: &dyn Fn(u32) -> bool,
    ) -> HashSet<(u32, u32)> {
        let mut found = HashSet::new();
        self.for_each_box_overlap(capsule, feet, margin, wanted, |pair| {
            found.insert(pair);
        });
        found
    }

    /// Replaces `out` with the hits of [`Self::box_overlaps`], retaining its capacity for the next query.
    /// Hits are in scene traversal order and can repeat when an owner has multiple registered props.
    pub fn box_overlaps_into(
        &self,
        capsule: Controller,
        feet: [f32; 3],
        margin: f32,
        wanted: impl FnMut(u32) -> bool,
        out: &mut Vec<(u32, u32)>,
    ) {
        out.clear();
        self.for_each_box_overlap(capsule, feet, margin, wanted, |pair| out.push(pair));
    }

    fn for_each_box_overlap(
        &self,
        capsule: Controller,
        feet: [f32; 3],
        margin: f32,
        mut wanted: impl FnMut(u32) -> bool,
        mut visit: impl FnMut((u32, u32)),
    ) {
        use super::placeables::PropShapeKind;
        use paragon_core::game::traps::PLACEABLE_MASK;
        use paragon_core::physics::physics_actor::{shape_groups_mask, trigger_twin_half_extents};
        let Ok(props) = self.0.props.lock() else {
            return;
        };
        let creature = controller_geometry(paragon_core::world::placement::Placed {
            controller: capsule,
            feet: CoreVec3::from_array(feet),
        });
        for prop in props.values().filter(|p| p.on && wanted(p.owner)) {
            for s in &prop.shapes {
                let PropShapeKind::Box {
                    half_extents,
                    box_index,
                } = s.kind
                else {
                    continue;
                };
                if shape_groups_mask(s.own, prop.written) & PLACEABLE_MASK == 0 {
                    continue;
                }
                let (_, rotation, centre) = (prop.placed * s.node * s.local).to_scale_rotation_translation();
                let twin = Geometry::Box {
                    centre: centre.to_array(),
                    rotation: rotation.to_array(),
                    half_extents: trigger_twin_half_extents(half_extents.core(), margin).to_array(),
                };
                if twin.overlaps(creature) {
                    visit((prop.owner, box_index));
                }
            }
        }
    }

    /// Queries all placeable shapes (`Own`: boxes, spheres, capsules, meshes; `Twin`: trigger boxes grown by
    /// `TRIGGER_MARGIN`) that a creature's report capsule either overlaps at `to_feet` (`at_end`) or sweeps through
    /// while moving from `from_feet` to `to_feet` (`swept`, only when not overlapping at `to_feet`).
    pub(crate) fn placeable_contacts_into(
        &self,
        capsule: Controller,
        from_feet: [f32; 3],
        to_feet: [f32; 3],
        mut own_wanted: impl FnMut(u32) -> bool,
        mut twin_wanted: impl FnMut(u32) -> bool,
        at_end: &mut Vec<PlaceableContact>,
        swept: &mut Vec<PlaceableContact>,
    ) {
        use super::placeables::PropShapeKind;
        use paragon_core::game::traps::{PLACEABLE_MASK, PlaceableShape, TRIGGER_MARGIN};
        use paragon_core::physics::physics_actor::{shape_groups_mask, trigger_twin_half_extents};
        use paragon_formats::collision::{
            Kind, creature_capsule, overlaps_mesh, overlaps_shape, pose_of, sweep_mesh, sweep_shape,
        };

        at_end.clear();
        swept.clear();
        let Ok(props) = self.0.props.lock() else {
            return;
        };
        let end_capsule = creature_capsule(to_feet, capsule.radius, capsule.height, capsule.above);
        let motion = [
            to_feet[0] - from_feet[0],
            to_feet[1] - from_feet[1],
            to_feet[2] - from_feet[2],
        ];
        let moving = motion[0] * motion[0] + motion[1] * motion[1] + motion[2] * motion[2] > 1e-12;
        let start_capsule = creature_capsule(from_feet, capsule.radius, capsule.height, capsule.above);

        for prop in props.values().filter(|p| p.on) {
            let check_own = own_wanted(prop.owner);
            let check_twin = twin_wanted(prop.owner);
            if !check_own && !check_twin {
                continue;
            }
            for (shape_index, s) in (0u32..).zip(&prop.shapes) {
                if shape_groups_mask(s.own, prop.written) & PLACEABLE_MASK == 0 {
                    continue;
                }
                let (_, rotation, centre) = (prop.placed * s.node * s.local).to_scale_rotation_translation();
                let pose = pose_of(rotation.to_array(), centre.to_array());
                let velocity = s.velocity.to_array();
                if check_own {
                    let overlaps_end = match &s.kind {
                        PropShapeKind::Box { half_extents, .. } => {
                            overlaps_shape(end_capsule, Kind::Box, half_extents.to_array(), 0.0, 0.0, pose)
                        }
                        PropShapeKind::Sphere { radius } => {
                            overlaps_shape(end_capsule, Kind::Sphere, [0.0; 3], *radius, 0.0, pose)
                        }
                        PropShapeKind::Capsule { radius, height } => {
                            overlaps_shape(end_capsule, Kind::Capsule, [0.0; 3], *radius, *height, pose)
                        }
                        PropShapeKind::Mesh { mesh } => overlaps_mesh(end_capsule, mesh, pose),
                    };
                    if overlaps_end {
                        at_end.push(PlaceableContact {
                            owner: prop.owner,
                            shape: PlaceableShape::Own(shape_index),
                            velocity,
                        });
                    } else if moving {
                        let swept_hit = match &s.kind {
                            PropShapeKind::Box { half_extents, .. } => sweep_shape(
                                start_capsule,
                                motion,
                                Kind::Box,
                                half_extents.to_array(),
                                0.0,
                                0.0,
                                pose,
                            )
                            .is_some(),
                            PropShapeKind::Sphere { radius } => {
                                sweep_shape(start_capsule, motion, Kind::Sphere, [0.0; 3], *radius, 0.0, pose).is_some()
                            }
                            PropShapeKind::Capsule { radius, height } => {
                                sweep_shape(start_capsule, motion, Kind::Capsule, [0.0; 3], *radius, *height, pose)
                                    .is_some()
                            }
                            PropShapeKind::Mesh { mesh } => sweep_mesh(start_capsule, motion, mesh, pose).is_some(),
                        };
                        if swept_hit {
                            swept.push(PlaceableContact {
                                owner: prop.owner,
                                shape: PlaceableShape::Own(shape_index),
                                velocity,
                            });
                        }
                    }
                }
                if check_twin
                    && let PropShapeKind::Box {
                        half_extents,
                        box_index,
                    } = s.kind
                {
                    let grown = trigger_twin_half_extents(half_extents.core(), TRIGGER_MARGIN).to_array();
                    if overlaps_shape(end_capsule, Kind::Box, grown, 0.0, 0.0, pose) {
                        at_end.push(PlaceableContact {
                            owner: prop.owner,
                            shape: PlaceableShape::Twin(box_index),
                            velocity,
                        });
                    } else if moving && sweep_shape(start_capsule, motion, Kind::Box, grown, 0.0, 0.0, pose).is_some() {
                        swept.push(PlaceableContact {
                            owner: prop.owner,
                            shape: PlaceableShape::Twin(box_index),
                            velocity,
                        });
                    }
                }
            }
        }
    }

    /// A physics particle's sphere swept from `from` to `to` through the scene: its centre at the touch and the touch's
    /// own normal, as the actor's contact gives it (the sweep's hit, `SweepHit::normal`; #363 item 11, where a second
    /// ray after the touch could miss and leave the normal up). A sphere already touching where it starts is held
    /// there: the sweep drops a touch at its start (PhysX's `CollideGeoms`, #246), so the start is asked apart, and its
    /// normal is up (inferred: what PhysX 2.8 reports for a body starting in contact is unread). This scene answers
    /// queries and simulates nothing, so the particle's actor (CreatePhysicsActor 0x00554080) is this sweep each step.
    pub fn particle_sweep(&self, from: [f32; 3], to: [f32; 3], radius: f32) -> Option<([f32; 3], [f32; 3])> {
        let collision = self.0.collision.read().ok()?;
        let motion = Vec3::from_array(to) - Vec3::from_array(from);
        let hit = collision.sweep_static(from, radius, motion.to_array())?;
        let centre = Vec3::from_array(from) + motion * hit.t;
        Some((centre.to_array(), hit.normal))
    }

    /// Whether a physics particle's sphere touches something where it is: born on the ground, it lands at once.
    pub fn particle_touches(&self, at: [f32; 3], radius: f32) -> bool {
        self.0
            .collision
            .read()
            .is_ok_and(|c| c.sweep_static(at, radius, [0.0; 3]).is_some())
    }

    /// A splat's probe of the ground under a point (SpawnSplat 0x005405E0): the segment from z + 2.0 to z - 1.75 under
    /// mask 0x20, else a ray from z + 3.0 straight down. The height met.
    pub fn splat_ground(&self, at: [f32; 3]) -> Option<f32> {
        let [x, y, z] = at;
        self.first_cast([x, y, z + 2.0], [x, y, z - 1.75], PARTICLE_MASK)
            .or_else(|| self.first_cast([x, y, z + 3.0], [x, y, z - SPLAT_RAY], PARTICLE_MASK))
            .map(|hit| hit.point[2])
    }

    /// How far along the segment the closest hit of the level's and the placeables' shapes under the walkers' mask
    /// ([`WALK_MASK`], 0x2011134 for IsSegmentClearExceptMover's flag 0, 0x0067D03A) is met; none where it meets
    /// nothing (the scene's closest-hit ray, slot 0x10 at 0x0067D0A9). The creatures' controllers are the caller's.
    pub fn segment_hit_distance(&self, from: [f32; 3], to: [f32; 3]) -> Option<f32> {
        self.first_cast(from, to, WALK_MASK).map(|h| h.distance)
    }

    /// Part of `CCArea::IsSegmentClearExceptMover` (0x0067CFA0): its creatures-excluded flag set, the ray of
    /// GetSafeLocation's reachable flag (0x0073E59D) and the segment `FanSearch` (0x0073DF70) casts from the start to a
    /// candidate (called at 0x0073E1DC and 0x0073E2C9, DAOLib dev/PATHFINDING.md :654): both ends lifted by
    /// [`paragon_core::world::placement::RAY_LIFT`] (0x0067D030), the closest hit of the level's and the placeables'
    /// shapes under [`SAFE_FLAG_MASK`] (0x0067D038) blocks it. The mover's own controller, the one hit that passes
    /// (0x0067D0C9), is in no mask that leaves creatures out.
    pub fn segment_clear_except_creatures(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        let lift = |[x, y, z]: [f32; 3]| [x, y, z + paragon_core::world::placement::RAY_LIFT];
        self.first_cast(lift(from), lift(to), SAFE_FLAG_MASK).is_none()
    }

    /// `CCArea::LineOfSight` (0x0067C3F0) as the script commands CheckLineOfSightObject/Vector use it (DAOLib
    /// dev/script_commands/math.md): the closest hit of the ray under mask 0x24 decides, as
    /// [`paragon_core::game::combat::attack::line_of_sight::line_of_sight_passes`] says, with no object ignored
    /// (CHECKLINEOFSIGHTOBJECT 0x00668DB0 passes -1). None: seen (0x0067C4AB). Creatures are outside the mask.
    pub fn line_of_sight(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        let Some(hit) = self.first_cast(from, to, SIGHT_MASK) else {
            return true;
        };
        paragon_core::game::combat::attack::line_of_sight::line_of_sight_passes(
            hit.bits0 & 0x4 != 0,
            self.owner_of(&hit),
            paragon_core::scripting::value::OBJECT_INVALID,
        )
    }

    /// The placeable a hit's shape belongs to, with whether it blocks sight; none for the level's shapes or one whose
    /// owner is not known.
    fn owner_of(&self, hit: &Hit) -> Option<(u32, bool)> {
        let prop = hit.prop?;
        self.0
            .props
            .lock()
            .ok()
            .and_then(|o| o.get(&prop).map(|p| (p.owner, p.blocks_sight)))
    }

    /// The explore camera's sweep (0x006490B0 over SweepCapsule 0x0082F600, DAOLib dev/COLLISION.md section 6): a
    /// capsule of `radius` 0.1 m tall in z moved from `from` to `to` under `mask`; where it first touches the level's
    /// shapes or the placeables' that are on, the point the engine makes of the hit (contact plus normal times the
    /// radius: the centre of the part of the capsule that touched), `from` where it overlaps there.
    pub fn camera_sweep(&self, from: [f32; 3], to: [f32; 3], radius: f32, mask: u32) -> Option<[f32; 3]> {
        const HEIGHT: f32 = 0.1;
        self.0
            .collision
            .read()
            .ok()?
            .sweep_capsule(from, to, radius, HEIGHT, mask)
    }

    /// Whether a ray between two points meets nothing under `mask` (0x00648DA0 with no radius).
    pub fn ray_clear(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> bool {
        self.first_cast(from, to, mask).is_none()
    }

    /// Whether a sphere at `at` meets nothing under `mask`, the level's shapes and the placeables' that are on
    /// (`World::OverlapSphereNearest` 0x006493E0 over the scene's slot +0x30, `PhysicsScene::OverlapSphere` 0x0082E980,
    /// which has no second mesh test).
    pub fn sphere_clear(&self, at: [f32; 3], radius: f32, mask: u32) -> bool {
        self.0
            .collision
            .read()
            .is_ok_and(|c| !c.overlaps_sphere(at, radius, mask))
    }

    pub fn first_cast(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> Option<Hit> {
        self.0.collision.read().ok()?.cast(from, to, mask)
    }

    /// An arrow's static ray (0x007E8C10): the closest shape under `mask` between two points, what it struck as
    /// [`paragon_core::game::combat::projectile::struck_by_static_ray`] classifies it (0x00648B70); none where it meets
    /// nothing or a hit of neither kind. A wall's surface is the level actor record's sound (0x0081C4F0). A placeable's
    /// shape takes its owner object's +0x2F0 (0x005429C0), the model's sound material, which the scene's hit now
    /// carries (`Hit::sound`); that the first top node is the model's is `inferred`.
    pub fn arrow_ray(
        &self,
        from: [f32; 3],
        to: [f32; 3],
        mask: u32,
    ) -> Option<([f32; 3], paragon_core::game::combat::projectile::Struck)> {
        let hit = self.first_cast(from, to, mask)?;
        let owner = self.owner_of(&hit).map(|(owner, _)| owner);
        paragon_core::game::combat::projectile::struck_by_static_ray(hit.bits0, owner, hit.sound)
            .map(|struck| (hit.point, struck))
    }

    #[cfg(feature = "remote")]
    /// The first thing a ray meets under a mask (debugging: the remote control's `paragon/sight`).
    pub fn first_hit(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> Option<Hit> {
        self.first_cast(from, to, mask)
    }

    /// What the cursor's ray meets from `eye` along `direction` (CastCursorRay 0x0070B590 over `World::Raycast`
    /// 0x006497A0): every shape [`CURSOR_MASK`] meets, nearest first (the qsort's comparator,
    /// `World::CompareHitsByCameraDistance` 0x0070B1A0, orders by the squared distance from the camera), each with the
    /// script object its placeable belongs to (none for the level's). Raycast's keep rule is core's
    /// [`paragon_core::input::pick::raycast`]: one hit for each object unless either is in the selection group (the
    /// selection-volume flag is set), level shapes carrying no id and all kept, and at most 32.
    /// INFERRED (#169): PhysX reports its hits in its own order, and the one kept of an object's several is taken here
    /// as its nearest; and a face seen from its back is no hit (`cast_all_front`: an explore camera inside a blocking
    /// volume meets none of its faces, as the game's ray does not).
    pub fn cursor_hits(&self, eye: [f32; 3], direction: [f32; 3]) -> Vec<(Hit, Option<u32>)> {
        let Ok(c) = self.0.collision.read() else {
            return Vec::new();
        };
        // The ray's reach is unbounded: `RaycastAllRay` (0x0082E830) passes maxDist as the float at 0x00AF0D18
        // (0x0082E913), which is FLT_MAX (bytes ff ff 7f 7f in the exe's .rdata); the segment's end is [`REACH`] out,
        // past any level.
        let to: [f32; 3] = std::array::from_fn(|i| eye[i] + direction[i] * REACH);
        let props = self.0.props.lock().ok();
        let met = c
            .cast_all_front(eye, to, super::CURSOR_MASK, CURSOR_HITS * 4)
            .into_iter()
            .map(|hit| {
                let owner = hit
                    .prop
                    .and_then(|p| props.as_ref().and_then(|o| o.get(&p).map(|prop| prop.owner)));
                (hit, owner)
            });
        // CastCursorRay passes the selection-volume flag (`PUSH 0x1` at 0x0070B662).
        paragon_core::input::pick::raycast(met, CURSOR_HITS, true, |(hit, owner)| (*owner, hit.bits0))
    }

    /// The scene's half of `World::RaycastObjectIds` (0x00648FC0 over `RaycastAllSegment`, slot 0x18): each object
    /// whose shape the segment meets under `mask`, with how far along it (`Hit::distance`) and the object's id, one for
    /// each object (the id appended only where `VectorIndexOf` does not find it, 0x00648FC0); level shapes carry no id
    /// and give none. The scene's own order is PhysX's; the nearest comes first here. The creatures' shapes are the
    /// host's other half (input/controls.rs `CreatureShapes`).
    pub fn object_ids(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> Vec<(f32, u32)> {
        if !raycast_all_segment_casts(from, to) {
            return Vec::new();
        }
        let (Ok(c), Ok(props)) = (self.0.collision.read(), self.0.props.lock()) else {
            return Vec::new();
        };
        if props.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for hit in c.cast_all(from, to, mask, OBJECT_IDS_HITS) {
            let owner = hit.prop.and_then(|p| props.get(&p)).map(|prop| prop.owner);
            if let Some(owner) = owner.filter(|owner| !out.iter().any(|(_, id)| id == owner)) {
                out.push((hit.distance, owner));
            }
        }
        out
    }

    /// What a sound's ray meets (`SoundOcclusionCache::Query` 0x00A2C700: `World::CollectRayHits` 0x00648BD0 under mask
    /// 0x1024): every shape between the two points, nearest first, each with the script object its placeable belongs to
    /// (none for the level's). INFERRED (#169): single-sided faces, as [`Ground::cursor_hits`]'s ray (the same scene
    /// query).
    ///
    /// `CollectRayHits` forwards to the current scene's slot 0x18, `PhysicsScene::RaycastAllSegment` (0x0082E420), as
    /// `RaycastObjectIds` does, and with no scene casts nothing (0x00648BD7). A segment too short for that function to
    /// cast ([`raycast_all_segment_casts`]) therefore meets nothing. The query's flag of 1 (0x00A2C845, passed through
    /// at 0x00648BE2) is the report's +0x30 (`RaycastReportAll::RaycastReportAll` 0x008220C6), which has
    /// `RaycastReportAll::onHit` (0x00828612) work out each hit's edge angle ([`paragon_assets::Hit::edge_angle`]).
    pub fn sound_ray(&self, from: [f32; 3], to: [f32; 3]) -> Vec<(Hit, Option<u32>)> {
        if !raycast_all_segment_casts(from, to) {
            return Vec::new();
        }
        let Ok(c) = self.0.collision.read() else {
            return Vec::new();
        };
        let props = self.0.props.lock().ok();
        c.cast_all_front(from, to, 0x1024, SOUND_RAY_HITS)
            .into_iter()
            .map(|hit| {
                let owner = hit
                    .prop
                    .and_then(|p| props.as_ref().and_then(|o| o.get(&p).map(|prop| prop.owner)));
                (hit, owner)
            })
            .collect()
    }

    /// `Combat::LineOfSight`'s ray (0x0067C750 over `CCArea::LineOfSightRaised` 0x0067C610 and `CCArea::LineOfSight`
    /// 0x0067C3F0, DAOLib dev/COMBAT.md; its ends and mask
    /// `paragon_core::game::combat::attack::line_of_sight::SightRay`'s): the closest hit under `mask` (0x24 at a
    /// creature or an area transition, 4 at another placeable) between the ends as given blocks, unless it is a
    /// placeable that is `ignore` (the target) or does not block sight (not a door or base type 8), or lies within 0.1
    /// m of `end` (the target's unraised point,
    /// [`paragon_core::game::combat::attack::line_of_sight::line_of_sight_raised`]). Clear with no hit.
    pub fn attack_sight(&self, from: [f32; 3], to: [f32; 3], ignore: u32, end: [f32; 3], mask: u32) -> bool {
        let Some(hit) = self.first_cast(from, to, mask) else {
            return true;
        };
        let passes = paragon_core::game::combat::attack::line_of_sight::line_of_sight_passes(
            hit.bits0 & 0x4 != 0,
            self.owner_of(&hit),
            ignore,
        );
        let point = CoreVec3::from_array;
        paragon_core::game::combat::attack::line_of_sight::line_of_sight_raised(passes, point(hit.point), point(end))
    }

    /// Whether one creature sees another (0x0067C530): the ray between their eyes, each
    /// [`paragon_core::game::combat::perception::EYE_HEIGHT`] above its place, is clear.
    pub fn sees(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        let (Some(a), Some(b)) = (world.place(a), world.place(b)) else {
            return true;
        };
        let eye = |p: [f32; 3]| [p[0], p[1], p[2] + paragon_core::game::combat::perception::EYE_HEIGHT];
        self.ray_clear(eye(a.position.to_array()), eye(b.position.to_array()), SIGHT_MASK)
    }
}
