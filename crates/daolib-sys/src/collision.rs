//! CPU PhysX queries over DAOLib's decoded static physics and placeable shapes (native/daolib_shim.h, "Collision").

use crate::{Result, ffi, last_error};

/// Where a ray met a shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub point: [f32; 3],
    /// Metres from the ray's start.
    pub distance: f32,
    /// The mask of the shape met.
    pub bits0: u32,
    /// The placeable met (`Collision::add_prop`'s id); none for the level.
    pub prop: Option<u32>,
    /// The room id of the level's actor met (its record's EnvRoomID); none for no record and for placeables.
    pub room: Option<i32>,
    /// The unit normal of the triangle met, on its upper side (z >= 0).
    pub normal: [f32; 3],
    /// The surface's sound (a `sound_geometry_mat_types` row): the fourth word of the level's actor record met, which the
    /// engine reads at 0x0081C4F0 for a ray's hit (DAOLib dev/COLLISION.md's actor record); 0 for no record. A placeable's shape gives its model's sound material instead (the first top node's `MMHNodeSoundMaterial`, 6330, which the exe caches at Object +0x2F0 by 0x00543E70; that the first top is the node is inferred, 0 with none).
    pub sound: i32,
    /// The ray report's edge angle in degrees (`RaycastReportAll::onHit` 0x00828400, record +0x30): how closely the ray passes
    /// a sphere's, box's (at most 45) or capsule's edge, seen from its start; 0 for any other shape.
    pub edge_angle: f32,
}

impl From<ffi::dl_collision_hit> for Hit {
    fn from(h: ffi::dl_collision_hit) -> Self {
        Hit {
            point: h.point,
            distance: h.distance,
            bits0: h.bits0,
            prop: u32::try_from(h.prop).ok(),
            room: (h.room != -1).then_some(h.room),
            normal: h.normal,
            sound: h.sound,
            edge_angle: h.edge_angle,
        }
    }
}

/// Where a swept capsule first touched something ([`Collision::sweep_first`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepHit {
    /// Along the motion: 0 at its start, 1 at its end.
    pub t: f32,
    /// The touch, on the surface touched.
    pub point: [f32; 3],
    /// Unit, out of the surface toward the capsule.
    pub normal: [f32; 3],
    /// The shape's mask; 0 for another capsule.
    pub bits0: u32,
    /// Which of the other capsules was touched; none for a shape of the scene.
    pub other: Option<usize>,
    /// The capsule touched it at its start (`t` is 0).
    pub starts_inside: bool,
}

/// A SpeedTree collision object as the DLL gives it (`CSpeedTreeRT::GetCollisionObject`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeObject {
    /// 0 sphere, 1 capsule, 2 box.
    pub kind: i32,
    pub position: [f32; 3],
    /// A sphere's radius; a capsule's radius and height; a box's three.
    pub dimensions: [f32; 3],
    /// Degrees.
    pub angles: [f32; 3],
}

/// One tree instance's collision: its objects, place, heading about z (radians) and scale.
#[derive(Clone, Debug)]
pub struct TreeActor {
    pub objects: std::sync::Arc<Vec<TreeObject>>,
    pub at: [f32; 3],
    pub yaw: f32,
    pub scale: f32,
}

/// A level's static shapes and placeables, with PhysX cooked meshes and analytic primitives; a ray meets a shape when
/// `bits0 & mask != 0`. The game's space, z up.
pub struct Collision(*mut ffi::Collision);

/// Parameters for the SDK capsule controller, in z-up world metres.
#[derive(Clone, Copy, Debug)]
pub struct ControllerMove {
    pub centre: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub motion: [f32; 3],
    pub step_offset: f32,
    pub contact_offset: f32,
    pub slope_limit: f32,
    pub min_distance: f32,
    pub elapsed: f32,
    pub mask: u32,
}

/// SDK controller centre and collision flags (sides=1, up=2, down=4).
#[derive(Clone, Copy, Debug)]
pub struct ControllerMoved {
    pub centre: [f32; 3],
    pub flags: u32,
}

// The scene is only written through &mut self; casts read it without shared state.
unsafe impl Send for Collision {}
unsafe impl Sync for Collision {}

impl Drop for Collision {
    fn drop(&mut self) {
        unsafe { ffi::dl_collision_free(self.0) }
    }
}

impl Default for Collision {
    fn default() -> Self {
        Self::new()
    }
}

impl Collision {
    /// An empty scene: no ray meets anything.
    pub fn new() -> Self {
        Self(unsafe { ffi::dl_collision_new() })
    }

    /// Runs the unmodified SDK character controller. Other controllers use the same p0/height/radius layout as
    /// `sweep_first`. Requires exclusive access: the SDK owns a scene, controllers and their query caches.
    pub fn move_controller(&mut self, movement: ControllerMove, others: &[[f32; 5]]) -> Result<ControllerMoved> {
        let raw = ffi::dl_controller_move {
            centre: movement.centre,
            radius: movement.radius,
            height: movement.height,
            motion: movement.motion,
            step: movement.step_offset,
            skin: movement.contact_offset,
            slope: movement.slope_limit,
            min_distance: movement.min_distance,
            dt: movement.elapsed,
            mask: movement.mask,
        };
        let mut moved = ControllerMoved {
            centre: movement.centre,
            flags: 0,
        };
        // SAFETY: the descriptors and output buffers live for this call, and &mut self excludes other scene access.
        let ok = unsafe {
            ffi::dl_collision_controller_move(
                self.0,
                &raw,
                others.as_ptr().cast(),
                u32::try_from(others.len()).unwrap_or(u32::MAX),
                moved.centre.as_mut_ptr(),
                &mut moved.flags,
            )
        };
        if ok == 0 { Err(last_error()) } else { Ok(moved) }
    }

    /// Adds a level's static shapes from its `.opf`; returns how many shapes it made.
    pub fn add_level(&mut self, opf: &[u8]) -> Result<usize> {
        let n = unsafe { ffi::dl_collision_add_level(self.0, opf.as_ptr(), opf.len()) };
        usize::try_from(n).map_err(|_| last_error())
    }

    /// Adds the static actors the engine makes for SpeedTree trees (`SpeedTreeInstance::CreatePhysicsActor`, 0x005313E0):
    /// each tree's collision objects, scaled and placed as the instance, at mask 0x01001020. The shapes added.
    pub fn add_trees(&mut self, trees: &[TreeActor]) -> usize {
        let instances: Vec<ffi::dl_tree_instance> = trees
            .iter()
            .map(|t| ffi::dl_tree_instance {
                objects: t.objects.as_ptr().cast(),
                count: t.objects.len(),
                at: t.at,
                yaw: t.yaw,
                scale: t.scale,
            })
            .collect();
        let n = unsafe { ffi::dl_collision_add_trees(self.0, instances.as_ptr(), instances.len()) };
        usize::try_from(n).unwrap_or(0)
    }

    /// Adds a placeable's shapes from its model's `.phy`, at `at` turned by the quaternion `turn`
    /// (x, y, z, w); its id, none for a model with no shapes. `mmh` is the model's hierarchy (empty for none): each
    /// shape is taken in the frame of the model node it hangs under.
    pub fn add_prop(&mut self, phy: &[u8], mmh: &[u8], at: [f32; 3], turn: [f32; 4]) -> Option<u32> {
        let n = unsafe {
            ffi::dl_collision_add_prop(
                self.0,
                phy.as_ptr(),
                phy.len(),
                mmh.as_ptr(),
                mmh.len(),
                at.as_ptr(),
                turn.as_ptr(),
            )
        };
        u32::try_from(n).ok()
    }

    /// Switches a placeable's shapes off and on (a door's state).
    pub fn set_prop_enabled(&mut self, prop: u32, enabled: bool) {
        unsafe { ffi::dl_collision_prop_enable(self.0, prop, i32::from(enabled)) }
    }

    /// Writes `mask` over the groups mask of every one of a placeable's shapes (`PhysicsActor::SetGroupsMask`
    /// 0x0081E5F0, as a door's `CCPlaceable::SetCollisionBlocking` 0x0074D350 writes its own or 1); 0 gives each shape
    /// its own again.
    pub fn set_prop_mask(&mut self, prop: u32, mask: u32) {
        unsafe { ffi::dl_collision_prop_set_mask(self.0, prop, mask) }
    }

    /// The OR of a placeable's shapes' own masks, 0 for no such placeable: one actor's groups mask
    /// (`PhysicsActor::GetGroupsMask` 0x0081E6C0) where the shapes are all one node's. The placeable's own (+0x6D8)
    /// is [`crate::physics_object_get_groups_mask`], the first of its node actors' that is not 0.
    pub fn prop_own_mask(&self, prop: u32) -> u32 {
        unsafe { ffi::dl_collision_prop_own_mask(self.0, prop) }
    }

    /// The box shapes of a placeable (a `.phy` box whose own groups mask has a bit of `mask_bit`) whose trigger twin a
    /// creature's capsule at `feet` overlaps, each box grown by `margin` on every half-extent (the engine's 0.2:
    /// `PhysicsActor::CreateTriggerShapes` 0x00820120). The shapes' numbers in the prop; a prop with no such box gives none.
    #[allow(clippy::too_many_arguments)]
    pub fn prop_trigger_overlaps(
        &self,
        prop: u32,
        feet: [f32; 3],
        radius: f32,
        height: f32,
        centre_above: f32,
        margin: f32,
        mask_bit: u32,
    ) -> Vec<u32> {
        let mut out = [0u32; 16];
        let n = unsafe {
            ffi::dl_collision_prop_trigger_overlaps(
                self.0,
                prop,
                feet.as_ptr(),
                radius,
                height,
                centre_above,
                margin,
                mask_bit,
                out.as_mut_ptr(),
                out.len() as u32,
            )
        };
        out[..(n as usize).min(out.len())].to_vec()
    }

    /// The model nodes a placeable's kinematic shapes hang under (a cobj's `MMHNodeCollisionObjType` 1: a door's
    /// leaf, a sliding wall), lower case, each once.
    pub fn prop_nodes(&self, prop: u32) -> Vec<String> {
        let n = unsafe { ffi::dl_collision_prop_node_count(self.0, prop) };
        (0..n)
            .map(|at| unsafe { std::ffi::CStr::from_ptr(ffi::dl_collision_prop_node(self.0, prop, at)) })
            .map(|name| name.to_string_lossy().into_owned())
            .collect()
    }

    /// Puts a placeable's kinematic shapes under `node` (lower case) where the node now is, its pose in the model
    /// given as a quaternion `turn` (x, y, z, w) and a place `at`: a kinematic actor follows its node's world matrix
    /// on every node update (`ObjectNode::UpdateWorldTransform` 0x0055E9D0 -> `PhysicsActor::SetGlobalPose`
    /// 0x0081E860; DAOLib dev/COLLISION.md section 2).
    pub fn set_prop_node_pose(&mut self, prop: u32, node: &str, turn: [f32; 4], at: [f32; 3]) {
        let Ok(node) = std::ffi::CString::new(node) else { return };
        unsafe { ffi::dl_collision_prop_set_node_pose(self.0, prop, node.as_ptr(), turn.as_ptr(), at.as_ptr()) }
    }

    /// Actual asset triangles; analytic boxes, spheres and capsules have no proxy triangles.
    pub fn triangle_count(&self) -> u64 {
        unsafe { ffi::dl_collision_triangle_count(self.0) }
    }

    /// Whether any of the level's own shapes (not the placeables') meets a ray of `mask`.
    pub fn level_meets(&self, mask: u32) -> bool {
        unsafe { ffi::dl_collision_level_meets(self.0, mask) != 0 }
    }

    /// The first room `IAreaLayout::RoomAt` (0x005D1E00) would consider at a point: a ray down from 2 m above `at` under the
    /// static geometry's mask (0x20), the first hit whose actor has a room id and whose shape is not a placeable's. None
    /// where there is none; [`Self::room_hits`] has them all, for the room list's test.
    pub fn room_at(&self, at: [f32; 3]) -> Option<i32> {
        let room = unsafe { ffi::dl_collision_room_at(self.0, at.as_ptr()) };
        (room != -1).then_some(room)
    }

    /// Every room id `IAreaLayout::RoomAt` (0x005D1E00) considers at a point, in the order of its ray's hits: those whose actor
    /// has a room id (not -1) and whose shape's groups lack bit 2 (the value 4, Placeables). The engine takes the first its
    /// room list holds (`GetRoomById` 0x005CFAF0), else the layout chunk. The SDK's report order is inferred nearest first.
    pub fn room_hits(&self, at: [f32; 3]) -> Vec<i32> {
        let mut rooms = [0i32; 64];
        let n = unsafe { ffi::dl_collision_room_hits(self.0, at.as_ptr(), rooms.as_mut_ptr(), rooms.len() as u32) };
        rooms[..n as usize].to_vec()
    }

    /// Whether a creature's capsule stood at `feet` overlaps a shape that `mask` meets (OverlapCapsule 0x0082EC20, DAOLib
    /// #233): vertical, of `radius`, its cylinder `height` long, its centre `centre_above` over the feet. A box, sphere
    /// or capsule is solid (a capsule wholly inside overlaps), a mesh is met by its triangles.
    pub fn overlaps_capsule(&self, feet: [f32; 3], radius: f32, height: f32, centre_above: f32, mask: u32) -> bool {
        unsafe { ffi::dl_collision_overlap_capsule(self.0, feet.as_ptr(), radius, height, centre_above, mask) != 0 }
    }

    /// A capsule of `radius` from `from` to `from` + (0, 0, `height`) swept along `to` - `from` against the shapes `mask`
    /// meets, as `overlaps_capsule` takes them (SweepCapsule 0x0082F600, CPU PhysX): the explore camera's pick of the
    /// hits (0x006490B0), the one nearest `from`, as its point plus its normal times the radius; none where it touches
    /// nothing.
    pub fn sweep_capsule(&self, from: [f32; 3], to: [f32; 3], radius: f32, height: f32, mask: u32) -> Option<[f32; 3]> {
        let mut centre = [0.0f32; 3];
        let met = unsafe {
            ffi::dl_collision_sweep_capsule(
                self.0,
                from.as_ptr(),
                to.as_ptr(),
                radius,
                height,
                mask,
                centre.as_mut_ptr(),
            )
        };
        (met != 0).then_some(centre)
    }

    /// The earliest touch of a vertical capsule moved by `motion`: from `p0` up `height` (between its caps' centres), of
    /// `radius`, against the shapes `mask` meets (as `overlaps_capsule` takes them) and against `others`, other vertical
    /// capsules given as their p0, height and radius (`[x, y, z, height, radius]`). A character controller's sweep
    /// (native/daolib_shim.h, `dl_collision_sweep_first`), backed by CPU PhysX 5.9.1; none where it touches nothing. A touch at the start
    /// (distance 0) is no touch, as PhysX's `CollideGeoms` drops it with no overlap recovery (#246).
    pub fn sweep_first(
        &self,
        p0: [f32; 3],
        height: f32,
        radius: f32,
        motion: [f32; 3],
        mask: u32,
        others: &[[f32; 5]],
    ) -> Option<SweepHit> {
        // SAFETY: a plain C struct of numbers, all zero a valid value.
        let mut hit: ffi::dl_sweep_hit = unsafe { std::mem::zeroed() };
        let met = unsafe {
            ffi::dl_collision_sweep_first(
                self.0,
                p0.as_ptr(),
                height,
                radius,
                motion.as_ptr(),
                mask,
                others.as_ptr().cast(),
                u32::try_from(others.len()).unwrap_or(u32::MAX),
                &mut hit,
            )
        };
        (met != 0).then(|| SweepHit {
            t: hit.t,
            point: hit.point,
            normal: hit.normal,
            bits0: hit.bits0,
            other: usize::try_from(hit.other).ok(),
            starts_inside: hit.starts_inside != 0,
        })
    }

    /// A sphere of `radius` at `centre` moved by `motion` against the level's static shapes alone, at every bits0, and
    /// not the placeables (an effect's physics particle collides with the statics, group 5, and nothing else: DAOLib
    /// dev/COLLISION.md section 7; `dl_collision_sweep_static`). The earliest touch past the start; a sphere already
    /// overlapping a shape at its start is a hit at t 0 with `starts_inside` and its normal up (inferred: the normal
    /// PhysX 2.8 reports for it is unread). A zero `motion` asks the overlap alone.
    pub fn sweep_static(&self, centre: [f32; 3], radius: f32, motion: [f32; 3]) -> Option<SweepHit> {
        // SAFETY: a plain C struct of numbers, all zero a valid value.
        let mut hit: ffi::dl_sweep_hit = unsafe { std::mem::zeroed() };
        let met = unsafe { ffi::dl_collision_sweep_static(self.0, centre.as_ptr(), radius, motion.as_ptr(), &mut hit) };
        (met != 0).then_some(SweepHit {
            t: hit.t,
            point: hit.point,
            normal: hit.normal,
            bits0: hit.bits0,
            other: None,
            starts_inside: hit.starts_inside != 0,
        })
    }

    /// The nearest shape the segment `from` to `to` meets under `mask`.
    pub fn cast(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> Option<Hit> {
        // SAFETY: a plain C struct of numbers, all zero a valid value.
        let mut hit: ffi::dl_collision_hit = unsafe { std::mem::zeroed() };
        let met = unsafe { ffi::dl_collision_cast(self.0, from.as_ptr(), to.as_ptr(), mask, &mut hit) };
        (met != 0).then(|| hit.into())
    }

    /// Every hit along the segment, nearest first, up to `capacity`.
    pub fn cast_all(&self, from: [f32; 3], to: [f32; 3], mask: u32, capacity: usize) -> Vec<Hit> {
        self.cast_all_with(from, to, mask, capacity, false)
    }

    /// [`Collision::cast_all`] without the hits on a triangle's back: a mesh shape is single-sided to a ray and a solid is
    /// hit from outside only, so a ray starting inside a volume meets none of its faces (the cursor's ray; inferred,
    /// PhysX 2.8's NX_MESH_DOUBLE_SIDED off).
    pub fn cast_all_front(&self, from: [f32; 3], to: [f32; 3], mask: u32, capacity: usize) -> Vec<Hit> {
        self.cast_all_with(from, to, mask, capacity, true)
    }

    fn cast_all_with(&self, from: [f32; 3], to: [f32; 3], mask: u32, capacity: usize, front: bool) -> Vec<Hit> {
        // SAFETY: as in `cast`.
        let mut hits: Vec<ffi::dl_collision_hit> = vec![unsafe { std::mem::zeroed() }; capacity];
        let cast = if front {
            ffi::dl_collision_cast_all_front
        } else {
            ffi::dl_collision_cast_all
        };
        let n = unsafe {
            cast(
                self.0,
                from.as_ptr(),
                to.as_ptr(),
                mask,
                hits.as_mut_ptr(),
                capacity as u32,
            )
        };
        hits.into_iter().take(n as usize).map(Hit::from).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Collision;

    /// `PhysicsActor::GetGroupsMask` 0x0081E6C0: with no actor and no shape the OR is never taken and the answer is the
    /// zeroed accumulator (0x0081E6CB), 0.
    #[test]
    fn physics_actor_get_groups_mask_of_no_shapes_is_zero() {
        let scene = Collision::new();
        assert_eq!(scene.prop_own_mask(0), 0);
        assert_eq!(scene.prop_own_mask(7), 0);
    }
}
