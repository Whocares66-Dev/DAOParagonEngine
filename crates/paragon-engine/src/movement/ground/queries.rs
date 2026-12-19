//! Ray casts, sweeps, overlaps, picking, and sight queries.

use super::Ground;
use super::walking::WALK_MASK;
use bevy::prelude::*;
use paragon_assets::Hit;
use paragon_core::game::combat::attack::line_of_sight as sight;
use paragon_core::input::pick::SELECTION;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::physics::physics_scene::raycast_all_segment_casts;
use paragon_core::world::placement::Controller;

/// The mask 0x0067CFA0 casts under for any flag but 0 (0x0067CFF0..0x0067D03A, DAOLib dev/PATHFINDING.md :636;
/// 0x0067D038 leaves ECX at it for a nonzero flag: 0x2011134 less the creature controllers' 0x10).
pub(super) const SAFE_FLAG_MASK: u32 = 0x0201_1124;
/// The mask of the eye-to-eye ray: placeables and static geometry.
pub const SIGHT_MASK: u32 = sight::CREATURE_SIGHT_MASK;
/// The cursor's ray (`GameModeExplore::CastCursorRay` 0x0070B590): `World::Raycast` (0x006497A0) with mask 0x2607 and
/// its selection-volume flag, which ORs in 0x20000 (0x00649841) before the scene's `RaycastAllRay` (0x0082E830, the
/// AND filter of DAOLib dev/COLLISION.md section 1: a shape is met when its bits0 shares a bit with the mask).
pub const CURSOR_MASK: u32 = 0x2607 | SELECTION;
/// The most hits the cursor's ray keeps (CastCursorRay's 0x20).
pub(crate) const CURSOR_HITS: usize = 32;
/// What a physics particle lands on: the mask a splat's own probes take (0x20: SpawnSplat 0x005405E0, both queries,
/// `push 0x20` at 0x00540ada). For the particle's actor: its shape has +0xD0 = 0x40 and +0xD4 = 6 or 1 (both inferred,
/// render-42's reading of 0x00551908), as `PhysicsSpriteParticle::CreatePhysicsActor` (0x00554080) makes it: +0xD0 =
/// 0x40 at 0x00554121, +0xD4 = 6 when the emitter's +0x20C is 1, else 1 (0x00554131..0x00554153), and what group 0x40
/// means, whether drops hit creatures, is still to be read in the exe.
const PARTICLE_MASK: u32 = 0x20;

pub(super) const REACH: f32 = 100_000.0;

/// A placeable shape contact found by [`Ground::placeable_contacts_into`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlaceableContact {
    pub(crate) owner: u32,
    pub(crate) shape: paragon_core::game::traps::PlaceableShape,
    pub(crate) velocity: [f32; 3],
}

impl Ground {
    /// Queries all placeable shapes (`Own`: boxes, spheres, capsules, meshes; `Twin`: trigger boxes grown by
    /// `TRIGGER_MARGIN`) that a creature's report capsule either overlaps at `to_feet` (`at_end`) or sweeps through
    /// while moving from `from_feet` to `to_feet` (`swept`, only when not overlapping at `to_feet`).
    #[allow(clippy::too_many_arguments)]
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
        use super::placeables::{Aabb, PropShapeKind, twin_half_extents};
        use paragon_core::game::traps::{PLACEABLE_MASK, PlaceableShape};
        use paragon_core::physics::physics_actor::shape_groups_mask;
        use paragon_formats::collision::{
            Kind, creature_capsule, overlaps_mesh, overlaps_shape, sweep_mesh, sweep_shape,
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
        let r = capsule.radius.max(0.0);
        let half_h = capsule.height * 0.5;
        let end_min = Vec3::new(to_feet[0] - r, to_feet[1] - r, to_feet[2] + capsule.above - half_h - r);
        let end_max = Vec3::new(to_feet[0] + r, to_feet[1] + r, to_feet[2] + capsule.above + half_h + r);
        let query_aabb = if moving {
            let start_min = Vec3::new(
                from_feet[0] - r,
                from_feet[1] - r,
                from_feet[2] + capsule.above - half_h - r,
            );
            let start_max = Vec3::new(
                from_feet[0] + r,
                from_feet[1] + r,
                from_feet[2] + capsule.above + half_h + r,
            );
            Aabb {
                min: start_min.min(end_min),
                max: start_max.max(end_max),
            }
        } else {
            Aabb {
                min: end_min,
                max: end_max,
            }
        };

        for prop in props.values().filter(|p| p.on) {
            if !prop.world_aabb.intersects(query_aabb) {
                continue;
            }
            let check_own = own_wanted(prop.owner);
            let check_twin = twin_wanted(prop.owner);
            if !check_own && !check_twin {
                continue;
            }
            for (shape_index, s) in (0u32..).zip(&prop.shapes) {
                if shape_groups_mask(s.own, prop.written) & PLACEABLE_MASK == 0 || !s.world_aabb.intersects(query_aabb)
                {
                    continue;
                }
                let pose = s.world_pose;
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
                        PropShapeKind::Mesh { shapes, index } => overlaps_mesh(end_capsule, &shapes[*index].mesh, pose),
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
                            PropShapeKind::Mesh { shapes, index } => {
                                sweep_mesh(start_capsule, motion, &shapes[*index].mesh, pose).is_some()
                            }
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
                    let grown = twin_half_extents(half_extents).to_array();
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
            .or_else(|| self.first_cast([x, y, z + 3.0], [x, y, z - REACH], PARTICLE_MASK))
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
        paragon_core::world::placement::segment_clear_except_mover(
            CoreVec3::from_array(from),
            CoreVec3::from_array(to),
            None,
            |origin, end| {
                self.first_cast(origin.to_array(), end.to_array(), SAFE_FLAG_MASK)
                    .map(|hit| hit.distance)
            },
        )
    }

    /// Script sight ignores no object (CHECKLINEOFSIGHTOBJECT 0x00668DB0 passes -1).
    pub fn line_of_sight(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        self.sight(from, to, SIGHT_MASK, sight::NO_IGNORE, None)
    }

    /// Combat casts the raised ray with the target ignored. A blocker close enough to the
    /// unraised end also passes the test.
    pub fn attack_sight(&self, from: [f32; 3], to: [f32; 3], ignore: u32, end: [f32; 3], mask: u32) -> bool {
        self.sight(from, to, mask, ignore, Some(CoreVec3::from_array(end)))
    }

    /// `CCArea::LineOfSight` (0x0067C3F0) uses only the closest hit. A clear ray passes
    /// (0x0067C4AB). GetActorObjectId returns OBJECT_INVALID when no owner is known.
    fn sight(&self, from: [f32; 3], to: [f32; 3], mask: u32, ignore: u32, end: Option<CoreVec3>) -> bool {
        let Some(hit) = self.first_cast(from, to, mask) else {
            return true;
        };
        let owner = self.owner_of(&hit);
        let passes = sight::line_of_sight_passes(
            hit.bits0 & sight::PLACEABLE_SIGHT_MASK != 0,
            owner.map_or(paragon_core::scripting::value::OBJECT_INVALID, |(id, _)| id),
            owner.map(|(_, blocks)| blocks),
            ignore,
        );
        end.map_or(passes, |end| {
            sight::line_of_sight_raised(passes, CoreVec3::from_array(hit.point), end)
        })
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
    /// as its nearest. Each shape answers as the SDK's does (`Collision::cast`): an explore camera inside a blocking box
    /// or behind a mesh's face meets none of its faces.
    pub fn cursor_hits(&self, eye: [f32; 3], direction: [f32; 3]) -> Vec<(Hit, Option<u32>)> {
        let Ok(c) = self.0.collision.read() else {
            return Vec::new();
        };
        // The ray's reach is unbounded: `RaycastAllRay` (0x0082E830) passes maxDist as the float at 0x00AF0D18
        // (0x0082E913), which is FLT_MAX (bytes ff ff 7f 7f in the exe's .rdata); the segment's end is [`REACH`] out,
        // past any level.
        let to: [f32; 3] = std::array::from_fn(|i| eye[i] + direction[i] * REACH);
        let props = self.0.props.lock().ok();
        // The scene's whole report (`RaycastAllRay` keeps every hit, a shape with no user record among them:
        // `RaycastReportRay::onHit` 0x00829900 never reads the shape's userData): the cast asked again, twice as large,
        // while it fills its buffer, so `World::Raycast`'s owner rule sees every hit before its 32 are kept.
        let mut capacity = CURSOR_HITS * 4;
        let mut report = c.cast_all_ray(eye, to, super::CURSOR_MASK, capacity);
        while report.len() >= capacity {
            capacity *= 2;
            report = c.cast_all_ray(eye, to, super::CURSOR_MASK, capacity);
        }
        let met = report.into_iter().map(|hit| {
            let owner = hit
                .prop
                .and_then(|p| props.as_ref().and_then(|o| o.get(&p).map(|prop| prop.owner)));
            (hit, owner)
        });
        // CastCursorRay passes the selection-volume flag (`PUSH 0x1` at 0x0070B662).
        paragon_core::input::pick::raycast(met, CURSOR_HITS, true, |(hit, owner)| (*owner, hit.bits0))
    }

    /// Placeable shape hits for the projectile host, with their distance for merging with creature hits.
    /// The core sweep filters repeated owners across all shapes and all three rays in one pass.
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
        for hit in c.cast_all(from, to, mask, usize::MAX) {
            let owner = hit.prop.and_then(|p| props.get(&p)).map(|prop| prop.owner);
            if let Some(owner) = owner {
                out.push((hit.distance, owner));
            }
        }
        out
    }

    /// What a sound's ray meets (`SoundOcclusionCache::Query` 0x00A2C700: `World::CollectRayHits` 0x00648BD0 under mask
    /// 0x1024): every shape between the two points, nearest first, each with the script object its placeable belongs to
    /// (none for the level's), each shape answering as the SDK's does (`Collision::cast`).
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
        c.cast_all(from, to, 0x1024, usize::MAX)
            .into_iter()
            .map(|hit| {
                let owner = hit
                    .prop
                    .and_then(|p| props.as_ref().and_then(|o| o.get(&p).map(|prop| prop.owner)));
                (hit, owner)
            })
            .collect()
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

#[cfg(test)]
mod cursor_ray_tests {
    use super::super::Ground;

    /// Fixture: the groups bit of the level's box, one the cursor's mask meets (placeables, 0x4).
    const BOX_BIT: u32 = 4;
    /// Fixture: how far along x the eye stands from the box's near face.
    const TO_FACE: f32 = 4.0;

    /// The cursor's ray shall meet a level shape with no user record, which the segment report passes over.
    /// [World::Raycast 0x006497A0 calls PhysicsScene::RaycastAllRay 0x0082E830, whose RaycastReportRay::onHit
    /// 0x00829900 reads no userData; RaycastReportAll::onHit 0x00828400 does. The shape's token of -1 in the actor's
    /// userProperties leaves its userData null, UserDataEncoder::NXU_notifyActor 0x0082A6F0]
    #[test]
    fn the_cursors_ray_meets_a_level_shape_with_no_user_record() {
        let xml = format!(
            r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103"><NxSceneDesc>
            <NxActorDesc hasBody="false" userProperties="-1,-1"><NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc>
            <NxGroupsMask bits0="{BOX_BIT}"/></NxShapeDesc></NxBoxShapeDesc></NxActorDesc>
            </NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#
        );
        // The game's `.opf` framing: the total length, the XML's length, the XML, no actor and no shape records.
        let mut bytes = ((xml.len() + 16) as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
        bytes.extend_from_slice(xml.as_bytes());
        bytes.extend_from_slice(&[0; 8]);
        let ground = Ground::empty();
        assert_eq!(ground.0.collision.write().unwrap().add_level(&bytes).unwrap(), 1);

        let eye = [-1.0 - TO_FACE, 0.0, 0.0];
        let segment = ground.with_collision(|c| c.cast_all(eye, [5.0, 0.0, 0.0], BOX_BIT, 8).len());
        assert_eq!(segment, Some(0), "fixture: the segment report passes the box over");
        let met = ground.cursor_hits(eye, [1.0, 0.0, 0.0]);
        assert_eq!(met.len(), 1, "{met:?}");
        let (hit, owner) = &met[0];
        assert_eq!(*owner, None, "a level shape has no object");
        assert!((hit.distance - TO_FACE).abs() < 1e-3, "{hit:?}");
    }
}
