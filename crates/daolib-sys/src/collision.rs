//! CPU PhysX queries over static physics and placeable shapes decoded by `paragon_formats::collision`
//! (native/paragon_native.h, "Collision scene").

use crate::{Error, Result};
use paragon_formats::collision as formats;
use std::ffi::{CStr, CString, c_char};

/// The C ABI of native/paragon_native.h's collision scene, field for field.
#[allow(non_camel_case_types)]
mod sys {
    use std::ffi::c_char;

    /// The opaque scene.
    #[repr(C)]
    pub struct dl_collision {
        _private: [u8; 0],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_collision_hit {
        pub point: [f32; 3],
        pub distance: f32,
        pub bits0: u32,
        pub prop: i32,
        pub room: i32,
        pub normal: [f32; 3],
        pub sound: i32,
        pub edge_angle: f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_tree_instance {
        pub objects: *const super::TreeObject,
        pub count: usize,
        pub at: [f32; 3],
        pub yaw: f32,
        pub scale: f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_sweep_hit {
        pub t: f32,
        pub point: [f32; 3],
        pub normal: [f32; 3],
        pub bits0: u32,
        pub other: i32,
        pub starts_inside: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_controller_move {
        pub centre: [f32; 3],
        pub radius: f32,
        pub height: f32,
        pub motion: [f32; 3],
        pub step: f32,
        pub skin: f32,
        pub slope: f32,
        pub min_distance: f32,
        pub dt: f32,
        pub mask: u32,
    }

    /// An indexed triangle mesh in its own frame: 3 floats per point, 3 indices per triangle (borrowed for the call).
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_parsed_mesh {
        pub points: *const f32,
        pub point_count: usize,
        pub indices: *const u32,
        pub triangle_count: usize,
    }

    impl dl_parsed_mesh {
        pub fn of(mesh: &paragon_formats::collision::TriangleMesh) -> Self {
            Self {
                points: mesh.points.as_ptr().cast(),
                point_count: mesh.points.len(),
                indices: mesh.triangles.as_ptr().cast(),
                triangle_count: mesh.triangles.len(),
            }
        }
    }

    /// One static level shape with its composed world pose.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_parsed_level_shape {
        pub kind: u32,
        pub bits0: u32,
        pub room: i32,
        pub sound: i32,
        pub mesh_index: i32,
        pub dimensions: [f32; 3],
        pub radius: f32,
        pub height: f32,
        pub rotation: [f32; 9],
        pub translation: [f32; 3],
    }

    /// One placeable shape, posed in its model.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_parsed_prop_shape {
        pub kind: u32,
        pub mask: u32,
        pub dimensions: [f32; 3],
        pub radius: f32,
        pub height: f32,
        pub local_rotation: [f32; 9],
        pub local_translation: [f32; 3],
        pub mesh: dl_parsed_mesh,
        pub is_kinematic: i32,
        pub node: *const c_char,
        pub inner_rotation: [f32; 9],
        pub inner_translation: [f32; 3],
    }

    unsafe extern "C" {
        pub fn dl_last_error() -> *const c_char;
        pub fn dl_collision_new() -> *mut dl_collision;
        pub fn dl_collision_free(collision: *mut dl_collision);
        pub fn dl_collision_add_level_parsed(
            collision: *mut dl_collision,
            meshes: *const dl_parsed_mesh,
            mesh_count: usize,
            shapes: *const dl_parsed_level_shape,
            shape_count: usize,
        ) -> i64;
        pub fn dl_collision_add_prop_parsed(
            collision: *mut dl_collision,
            shapes: *const dl_parsed_prop_shape,
            shape_count: usize,
            at: *const f32,
            turn: *const f32,
            sound_material: i32,
            mesh_cache_key: u64,
        ) -> i64;
        pub fn dl_collision_add_trees(
            collision: *mut dl_collision,
            trees: *const dl_tree_instance,
            count: usize,
        ) -> i64;
        pub fn dl_collision_prop_enable(collision: *mut dl_collision, prop: u32, enabled: i32);
        pub fn dl_collision_prop_set_mask(collision: *mut dl_collision, prop: u32, mask: u32);
        pub fn dl_collision_prop_own_mask(collision: *const dl_collision, prop: u32) -> u32;
        pub fn dl_collision_prop_node_count(collision: *const dl_collision, prop: u32) -> u32;
        pub fn dl_collision_prop_node(collision: *const dl_collision, prop: u32, at: u32) -> *const c_char;
        pub fn dl_collision_prop_set_node_pose(
            collision: *mut dl_collision,
            prop: u32,
            node: *const c_char,
            turn: *const f32,
            at: *const f32,
        );
        pub fn dl_collision_triangle_count(collision: *const dl_collision) -> u64;
        pub fn dl_collision_level_meets(collision: *const dl_collision, mask: u32) -> i32;
        pub fn dl_collision_cast(
            collision: *const dl_collision,
            from: *const f32,
            to: *const f32,
            mask: u32,
            hit: *mut dl_collision_hit,
        ) -> i32;
        pub fn dl_collision_cast_all(
            collision: *const dl_collision,
            from: *const f32,
            to: *const f32,
            mask: u32,
            hits: *mut dl_collision_hit,
            capacity: u32,
        ) -> u32;
        pub fn dl_collision_cast_all_front(
            collision: *const dl_collision,
            from: *const f32,
            to: *const f32,
            mask: u32,
            hits: *mut dl_collision_hit,
            capacity: u32,
        ) -> u32;
        pub fn dl_collision_room_hits(
            collision: *const dl_collision,
            at: *const f32,
            rooms: *mut i32,
            capacity: u32,
        ) -> u32;
        pub fn dl_collision_room_at(collision: *const dl_collision, at: *const f32) -> i32;
        pub fn dl_collision_overlap_capsule(
            collision: *const dl_collision,
            feet: *const f32,
            radius: f32,
            height: f32,
            centre_above: f32,
            mask: u32,
        ) -> i32;
        pub fn dl_collision_overlap_sphere(
            collision: *const dl_collision,
            centre: *const f32,
            radius: f32,
            mask: u32,
        ) -> i32;
        pub fn dl_collision_sweep_capsule(
            collision: *const dl_collision,
            from: *const f32,
            to: *const f32,
            radius: f32,
            height: f32,
            mask: u32,
            centre: *mut f32,
        ) -> i32;
        pub fn dl_collision_sweep_first(
            collision: *const dl_collision,
            p0: *const f32,
            height: f32,
            radius: f32,
            motion: *const f32,
            mask: u32,
            others: *const f32,
            count: u32,
            hit: *mut dl_sweep_hit,
        ) -> i32;
        pub fn dl_collision_sweep_static(
            collision: *const dl_collision,
            centre: *const f32,
            radius: f32,
            motion: *const f32,
            hit: *mut dl_sweep_hit,
        ) -> i32;
        pub fn dl_collision_controller_move(
            collision: *mut dl_collision,
            movement: *const dl_controller_move,
            others: *const f32,
            count: u32,
            centre: *mut f32,
            flags: *mut u32,
        ) -> i32;
    }
}

/// The native layer's last failure sentence.
fn last_error() -> Error {
    // SAFETY: a thread-local NUL-terminated string the native layer owns, or null.
    let p: *const c_char = unsafe { sys::dl_last_error() };
    if p.is_null() {
        return Error(String::new());
    }
    Error(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

/// FNV-1a, 64 bits: a model's `.phy` as the key its cooked meshes are shared under.
fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Whether the scene makes an analytic solid of the kind.
fn primitive(kind: formats::Kind) -> bool {
    matches!(
        kind,
        formats::Kind::Box | formats::Kind::Sphere | formats::Kind::Capsule
    )
}

/// Whether a mesh has a triangle whose three indices are all points of it (the native layer keeps those alone).
fn has_triangles(mesh: &formats::TriangleMesh) -> bool {
    let n = mesh.points.len();
    mesh.triangles.iter().any(|t| t.iter().all(|&i| (i as usize) < n))
}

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
    /// The surface's sound (a `sound_geometry_mat_types` row): the fourth word of the level's actor record met, which
    /// the engine reads at 0x0081C4F0 for a ray's hit (DAOLib dev/COLLISION.md's actor record); 0 for no record. A
    /// placeable's shape gives its model's sound material instead (the first top node's `MMHNodeSoundMaterial`, 6330,
    /// which the exe caches at Object +0x2F0 by 0x00543E70; that the first top is the node is inferred, 0 with none).
    pub sound: i32,
    /// The ray report's edge angle in degrees (`RaycastReportAll::onHit` 0x00828400, record +0x30): how closely the ray
    /// passes a sphere's, box's (at most 45) or capsule's edge, seen from its start; 0 for any other shape.
    pub edge_angle: f32,
}

impl From<sys::dl_collision_hit> for Hit {
    fn from(h: sys::dl_collision_hit) -> Self {
        Self {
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
pub struct Collision(*mut sys::dl_collision);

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
        unsafe { sys::dl_collision_free(self.0) }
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
        Self(unsafe { sys::dl_collision_new() })
    }

    /// Runs the unmodified SDK character controller. Other controllers use the same p0/height/radius layout as
    /// `sweep_first`. Requires exclusive access: the SDK owns a scene, controllers and their query caches.
    pub fn move_controller(&mut self, movement: ControllerMove, others: &[[f32; 5]]) -> Result<ControllerMoved> {
        let raw = sys::dl_controller_move {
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
            sys::dl_collision_controller_move(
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
        let Some(physics) = formats::static_physics_of(opf) else {
            return Err(Error("not a static physics collection".into()));
        };
        if !physics.xml && !physics.binary {
            return Err(Error(
                "the static physics stream is neither XML nor NXU's binary form: core read its records alone".into(),
            ));
        }
        let meshes: Vec<sys::dl_parsed_mesh> = physics.meshes.iter().map(sys::dl_parsed_mesh::of).collect();
        let mut shapes = Vec::new();
        for actor in &physics.actors {
            // The actor record's fourth word, the surface's sound row (0x0081C4F0 reads the record's +0xC).
            let sound = usize::try_from(actor.record)
                .ok()
                .and_then(|r| physics.actor_records.get(r))
                .map_or(0, |r| r.sound);
            for shape in &actor.shapes {
                let mesh = usize::try_from(shape.mesh).ok().filter(|&m| m < physics.meshes.len());
                let is_mesh =
                    shape.kind == formats::Kind::Mesh && mesh.is_some_and(|m| has_triangles(&physics.meshes[m]));
                if !is_mesh && !primitive(shape.kind) {
                    continue;
                }
                let pose = formats::compose(actor.global_pose, shape.local_pose);
                shapes.push(sys::dl_parsed_level_shape {
                    kind: shape.kind as u32,
                    bits0: shape.groups_mask[0],
                    room: actor.room,
                    sound,
                    mesh_index: if is_mesh { shape.mesh } else { -1 },
                    dimensions: shape.dimensions,
                    radius: shape.radius,
                    height: shape.height,
                    rotation: pose.rotation,
                    translation: pose.translation,
                });
            }
        }
        // SAFETY: the meshes' and shapes' arrays, and the parsed physics they borrow from, live for this call.
        let n = unsafe {
            sys::dl_collision_add_level_parsed(self.0, meshes.as_ptr(), meshes.len(), shapes.as_ptr(), shapes.len())
        };
        usize::try_from(n).map_err(|_| last_error())
    }

    /// Adds the static actors the engine makes for SpeedTree trees (`SpeedTreeInstance::CreatePhysicsActor`,
    /// 0x005313E0): each tree's collision objects, scaled and placed as the instance, at mask 0x01001020. The shapes
    /// added.
    pub fn add_trees(&mut self, trees: &[TreeActor]) -> usize {
        let instances: Vec<sys::dl_tree_instance> = trees
            .iter()
            .map(|t| sys::dl_tree_instance {
                objects: t.objects.as_ptr().cast(),
                count: t.objects.len(),
                at: t.at,
                yaw: t.yaw,
                scale: t.scale,
            })
            .collect();
        let n = unsafe { sys::dl_collision_add_trees(self.0, instances.as_ptr(), instances.len()) };
        usize::try_from(n).unwrap_or(0)
    }

    /// Adds a placeable's shapes from its model's `.phy`, at `at` turned by the quaternion `turn`
    /// (x, y, z, w); its id, none for a model with no shapes. `mmh` is the model's hierarchy (empty for none): each
    /// shape is taken in the frame of the model node it hangs under.
    pub fn add_prop(&mut self, phy: &[u8], mmh: &[u8], at: [f32; 3], turn: [f32; 4]) -> Option<u32> {
        let file = paragon_formats::gff4::File::parse(phy).ok()?;
        // Each shape in its .mmh node's frame, a capsule stood up, as the engine poses the actor (ShapesOf with the
        // model and LocalPoseOf; DAOLib dev/COLLISION.md section 2). Without the model, the file's own poses.
        let hierarchy = (!mmh.is_empty())
            .then(|| paragon_formats::model::read(mmh).ok())
            .flatten();
        let shapes = match &hierarchy {
            Some(model) => formats::shapes_of_with_model(&file, model),
            None => formats::shapes_of(&file),
        };
        let sound_material = hierarchy.as_ref().map_or(0, |h| i32::from(h.sound_material()));
        // A kinematic shape (cobj MMHNodeCollisionObjType 1 under a model node) follows its node; the native layer
        // lower-cases the name.
        let nodes: Vec<Option<CString>> = shapes
            .iter()
            .map(|shape| {
                let kinematic =
                    hierarchy.is_some() && primitive(shape.kind) && shape.object_type == 1 && !shape.node.is_empty();
                kinematic.then(|| {
                    let name = shape.node.split('\0').next().unwrap_or_default();
                    CString::new(name).unwrap_or_default()
                })
            })
            .collect();
        let parsed: Vec<sys::dl_parsed_prop_shape> = shapes
            .iter()
            .zip(&nodes)
            .map(|(shape, node)| {
                let local = formats::local_pose_of(shape);
                // Its pose under its node: LocalPoseOf without the node's rest frame.
                let inner = if node.is_some() {
                    formats::local_pose_of(&formats::Shape {
                        frame: formats::Pose::default(),
                        ..shape.clone()
                    })
                } else {
                    formats::Pose::default()
                };
                sys::dl_parsed_prop_shape {
                    kind: shape.kind as u32,
                    mask: shape.mask,
                    dimensions: shape.dimensions,
                    radius: shape.radius,
                    height: shape.height,
                    local_rotation: local.rotation,
                    local_translation: local.translation,
                    mesh: sys::dl_parsed_mesh::of(&shape.mesh),
                    is_kinematic: i32::from(node.is_some()),
                    node: node.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
                    inner_rotation: inner.rotation,
                    inner_translation: inner.translation,
                }
            })
            .collect();
        // SAFETY: the shapes, their meshes and node names, and the pose arrays live for this call; the native layer
        // copies what it keeps.
        let n = unsafe {
            sys::dl_collision_add_prop_parsed(
                self.0,
                parsed.as_ptr(),
                parsed.len(),
                at.as_ptr(),
                turn.as_ptr(),
                sound_material,
                fnv1a64(phy),
            )
        };
        u32::try_from(n).ok()
    }

    /// Switches a placeable's shapes off and on (a door's state).
    pub fn set_prop_enabled(&mut self, prop: u32, enabled: bool) {
        unsafe { sys::dl_collision_prop_enable(self.0, prop, i32::from(enabled)) }
    }

    /// Writes `mask` over the groups mask of every one of a placeable's shapes (`PhysicsActor::SetGroupsMask`
    /// 0x0081E5F0, as a door's `CCPlaceable::SetCollisionBlocking` 0x0074D350 writes its own or 1); 0 gives each shape
    /// its own again.
    pub fn set_prop_mask(&mut self, prop: u32, mask: u32) {
        unsafe { sys::dl_collision_prop_set_mask(self.0, prop, mask) }
    }

    /// The OR of a placeable's shapes' own masks, 0 for no such placeable: one actor's groups mask
    /// (`PhysicsActor::GetGroupsMask` 0x0081E6C0) where the shapes are all one node's. The placeable's own (+0x6D8)
    /// is [`crate::physics_object_get_groups_mask`], the first of its node actors' that is not 0.
    pub fn prop_own_mask(&self, prop: u32) -> u32 {
        unsafe { sys::dl_collision_prop_own_mask(self.0, prop) }
    }

    /// The model nodes a placeable's kinematic shapes hang under (a cobj's `MMHNodeCollisionObjType` 1: a door's
    /// leaf, a sliding wall), lower case, each once.
    pub fn prop_nodes(&self, prop: u32) -> Vec<String> {
        let n = unsafe { sys::dl_collision_prop_node_count(self.0, prop) };
        (0..n)
            .map(|at| unsafe { CStr::from_ptr(sys::dl_collision_prop_node(self.0, prop, at)) })
            .map(|name| name.to_string_lossy().into_owned())
            .collect()
    }

    /// Puts a placeable's kinematic shapes under `node` (lower case) where the node now is, its pose in the model
    /// given as a quaternion `turn` (x, y, z, w) and a place `at`: a kinematic actor follows its node's world matrix
    /// on every node update (`ObjectNode::UpdateWorldTransform` 0x0055E9D0 -> `PhysicsActor::SetGlobalPose`
    /// 0x0081E860; DAOLib dev/COLLISION.md section 2).
    pub fn set_prop_node_pose(&mut self, prop: u32, node: &str, turn: [f32; 4], at: [f32; 3]) {
        let Ok(node) = CString::new(node) else { return };
        unsafe { sys::dl_collision_prop_set_node_pose(self.0, prop, node.as_ptr(), turn.as_ptr(), at.as_ptr()) }
    }

    /// Actual asset triangles; analytic boxes, spheres and capsules have no proxy triangles.
    pub fn triangle_count(&self) -> u64 {
        unsafe { sys::dl_collision_triangle_count(self.0) }
    }

    /// Whether any of the level's own shapes (not the placeables') meets a ray of `mask`.
    pub fn level_meets(&self, mask: u32) -> bool {
        unsafe { sys::dl_collision_level_meets(self.0, mask) != 0 }
    }

    /// The first room `IAreaLayout::RoomAt` (0x005D1E00) would consider at a point: a ray down from 2 m above `at`
    /// under the static geometry's mask (0x20), the first hit whose actor has a room id and whose shape is not a
    /// placeable's. None where there is none; [`Self::room_hits`] has them all, for the room list's test.
    pub fn room_at(&self, at: [f32; 3]) -> Option<i32> {
        let room = unsafe { sys::dl_collision_room_at(self.0, at.as_ptr()) };
        (room != -1).then_some(room)
    }

    /// Every room id `IAreaLayout::RoomAt` (0x005D1E00) considers at a point, in the order of its ray's hits: those
    /// whose actor has a room id (not -1) and whose shape's groups lack bit 2 (the value 4, Placeables). The engine
    /// takes the first its room list holds (`GetRoomById` 0x005CFAF0), else the layout chunk. The SDK's report order is
    /// inferred nearest first.
    pub fn room_hits(&self, at: [f32; 3]) -> Vec<i32> {
        let mut rooms = [0i32; 64];
        let n = unsafe { sys::dl_collision_room_hits(self.0, at.as_ptr(), rooms.as_mut_ptr(), rooms.len() as u32) };
        rooms[..n as usize].to_vec()
    }

    /// Whether a creature's capsule stood at `feet` overlaps a shape that `mask` meets (OverlapCapsule 0x0082EC20,
    /// DAOLib #233): vertical, of `radius`, its cylinder `height` long, its centre `centre_above` over the feet. A box,
    /// sphere or capsule is solid (a capsule wholly inside overlaps), a mesh is met by its triangles where one also
    /// meets the box OverlapCapsule asks of it (centred between the caps' centres, half sizes radius, radius and the
    /// length between them, 0x0082EDE5-0x0082EF3C; DAOLib #345).
    pub fn overlaps_capsule(&self, feet: [f32; 3], radius: f32, height: f32, centre_above: f32, mask: u32) -> bool {
        unsafe { sys::dl_collision_overlap_capsule(self.0, feet.as_ptr(), radius, height, centre_above, mask) != 0 }
    }

    /// Whether a sphere at `centre` of `radius` overlaps a shape that `mask` meets (OverlapSphere 0x0082E980): shapes
    /// as [`Self::overlaps_capsule`] takes them, a mesh by its triangles alone, with no box test.
    pub fn overlaps_sphere(&self, centre: [f32; 3], radius: f32, mask: u32) -> bool {
        unsafe { sys::dl_collision_overlap_sphere(self.0, centre.as_ptr(), radius, mask) != 0 }
    }

    /// A capsule of `radius` from `from` to `from` + (0, 0, `height`) swept along `to` - `from` against the shapes
    /// `mask` meets, as `overlaps_capsule` takes them (SweepCapsule 0x0082F600, CPU PhysX): the explore camera's pick
    /// of the hits (0x006490B0), the one nearest `from`, as its point plus its normal times the radius; none where it
    /// touches nothing.
    pub fn sweep_capsule(&self, from: [f32; 3], to: [f32; 3], radius: f32, height: f32, mask: u32) -> Option<[f32; 3]> {
        let mut centre = [0.0f32; 3];
        let met = unsafe {
            sys::dl_collision_sweep_capsule(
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

    /// The earliest touch of a vertical capsule moved by `motion`: from `p0` up `height` (between its caps' centres),
    /// of `radius`, against the shapes `mask` meets (as `overlaps_capsule` takes them) and against `others`, other
    /// vertical capsules given as their p0, height and radius (`[x, y, z, height, radius]`). A character controller's
    /// sweep (native/daolib_shim.h, `dl_collision_sweep_first`), backed by CPU PhysX 5.9.1; none where it touches
    /// nothing. A touch at the start (distance 0) is no touch, as PhysX's `CollideGeoms` drops it with no overlap
    /// recovery (#246).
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
        let mut hit: sys::dl_sweep_hit = unsafe { std::mem::zeroed() };
        let met = unsafe {
            sys::dl_collision_sweep_first(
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
        let mut hit: sys::dl_sweep_hit = unsafe { std::mem::zeroed() };
        let met = unsafe { sys::dl_collision_sweep_static(self.0, centre.as_ptr(), radius, motion.as_ptr(), &mut hit) };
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
        let mut hit: sys::dl_collision_hit = unsafe { std::mem::zeroed() };
        let met = unsafe { sys::dl_collision_cast(self.0, from.as_ptr(), to.as_ptr(), mask, &mut hit) };
        (met != 0).then(|| hit.into())
    }

    /// Every hit along the segment, nearest first, up to `capacity`.
    pub fn cast_all(&self, from: [f32; 3], to: [f32; 3], mask: u32, capacity: usize) -> Vec<Hit> {
        self.cast_all_with(from, to, mask, capacity, false)
    }

    /// [`Collision::cast_all`] without the hits on a triangle's back: a mesh shape is single-sided to a ray and a solid
    /// is hit from outside only, so a ray starting inside a volume meets none of its faces (the cursor's ray; inferred,
    /// PhysX 2.8's NX_MESH_DOUBLE_SIDED off).
    pub fn cast_all_front(&self, from: [f32; 3], to: [f32; 3], mask: u32, capacity: usize) -> Vec<Hit> {
        self.cast_all_with(from, to, mask, capacity, true)
    }

    fn cast_all_with(&self, from: [f32; 3], to: [f32; 3], mask: u32, capacity: usize, front: bool) -> Vec<Hit> {
        // SAFETY: as in `cast`.
        let mut hits: Vec<sys::dl_collision_hit> = vec![unsafe { std::mem::zeroed() }; capacity];
        let cast = if front {
            sys::dl_collision_cast_all_front
        } else {
            sys::dl_collision_cast_all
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

    use super::{TreeActor, TreeObject};
    use std::sync::Arc;

    /// The groups mask `SpeedTreeInstance::CreatePhysicsActor` 0x005313E0 gives every shape of a tree (0x0053167B).
    const TREE_MASK: u32 = 0x0100_1020;

    fn object(kind: i32, position: [f32; 3], dimensions: [f32; 3], angles: [f32; 3]) -> TreeObject {
        TreeObject {
            kind,
            position,
            dimensions,
            angles,
        }
    }

    fn tree(objects: Vec<TreeObject>, at: [f32; 3], yaw: f32, scale: f32) -> TreeActor {
        TreeActor {
            objects: Arc::new(objects),
            at,
            yaw,
            scale,
        }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    /// 0x00531444: with no collision object the actor is not made; nothing is added and nothing is met, and a tree
    /// beside it with objects still gets its own.
    #[test]
    fn create_physics_actor_makes_nothing_for_a_tree_without_collision_objects() {
        let mut scene = Collision::new();
        assert_eq!(scene.add_trees(&[tree(Vec::new(), [10.0, 0.0, 0.0], 0.0, 1.0)]), 0);
        assert!(scene.cast([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], u32::MAX).is_none());

        let sphere = object(0, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 3]);
        let added = scene.add_trees(&[
            tree(Vec::new(), [10.0, 0.0, 0.0], 0.0, 1.0),
            tree(vec![sphere], [30.0, 0.0, 0.0], 0.0, 1.0),
        ]);
        assert_eq!(added, 1);
        assert!(scene.cast([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], u32::MAX).is_none());
        assert!(scene.cast([20.0, 0.0, 0.0], [40.0, 0.0, 0.0], u32::MAX).is_some());
    }

    /// Type 0: `SphereShapePrototype(scale * dimensions[0])` (0x005315AA).
    #[test]
    fn create_physics_actor_makes_a_sphere_of_the_scaled_radius() {
        let mut scene = Collision::new();
        let sphere = object(0, [0.0; 3], [2.0, 9.0, 9.0], [0.0; 3]);
        assert_eq!(scene.add_trees(&[tree(vec![sphere], [10.0, 0.0, 0.0], 0.0, 0.5)]), 1);
        let hit = scene
            .cast([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], TREE_MASK)
            .expect("the sphere is met");
        assert!(near(hit.point[0], 9.0), "radius 2 * 0.5 = 1: met at {:?}", hit.point);
        assert!(
            scene.cast([0.0, 0.0, 1.2], [20.0, 0.0, 1.2], TREE_MASK).is_none(),
            "no higher than 1"
        );
        assert!(scene.cast([10.0, 0.0, 10.0], [10.0, 0.0, 1.2], TREE_MASK).is_none());
    }

    /// Type 1: `CapsuleShapePrototype(scale * dimensions[0], scale * dimensions[1])` (0x0053155C-0x00531583), the
    /// radius and the height between the caps' centres, stood up along z from the ground by its prototype (0x0052D380:
    /// centre at radius + height / 2).
    #[test]
    fn create_physics_actor_makes_a_capsule_of_the_scaled_radius_and_height_standing_up() {
        let mut scene = Collision::new();
        let capsule = object(1, [0.0; 3], [0.5, 2.0, 9.0], [0.0; 3]);
        assert_eq!(scene.add_trees(&[tree(vec![capsule], [10.0, 0.0, 0.0], 0.0, 2.0)]), 1);
        // Radius 1, height 4: from z 0 to 1 + 4 + 1 = 6, its axis at (10, 0).
        let hit = scene
            .cast([0.0, 0.0, 3.0], [20.0, 0.0, 3.0], TREE_MASK)
            .expect("the trunk is met");
        assert!(near(hit.point[0], 9.0), "radius 1: met at {:?}", hit.point);
        let top = scene
            .cast([10.0, 0.0, 20.0], [10.0, 0.0, -20.0], TREE_MASK)
            .expect("the top cap is met");
        assert!(near(top.point[2], 6.0), "top at 6: met at {:?}", top.point);
        let bottom = scene
            .cast([10.0, 0.0, -20.0], [10.0, 0.0, 20.0], TREE_MASK)
            .expect("the bottom cap is met");
        assert!(near(bottom.point[2], 0.0), "bottom at 0: met at {:?}", bottom.point);
        let side = scene
            .cast([10.0, -20.0, 3.0], [10.0, 20.0, 3.0], TREE_MASK)
            .expect("met across y");
        assert!(
            near(side.point[1], -1.0),
            "as wide in y as in x: met at {:?}",
            side.point
        );
    }

    /// Type 2: `BoxShapePrototype` of (scale * dimensions[0], scale * dimensions[1], scale * dimensions[2])
    /// (0x005314D4-0x00531535), each a half-extent.
    #[test]
    fn create_physics_actor_makes_a_box_of_the_scaled_dimensions() {
        let mut scene = Collision::new();
        let cube = object(2, [0.0; 3], [0.5, 1.0, 1.5], [0.0; 3]);
        assert_eq!(scene.add_trees(&[tree(vec![cube], [10.0, 0.0, 0.0], 0.0, 2.0)]), 1);
        let x = scene
            .cast([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], TREE_MASK)
            .expect("met along x");
        assert!(near(x.point[0], 9.0), "half-extent 1 in x: {:?}", x.point);
        let y = scene
            .cast([10.0, -20.0, 0.0], [10.0, 20.0, 0.0], TREE_MASK)
            .expect("met along y");
        assert!(near(y.point[1], -2.0), "half-extent 2 in y: {:?}", y.point);
        let z = scene
            .cast([10.0, 0.0, 20.0], [10.0, 0.0, -20.0], TREE_MASK)
            .expect("met along z");
        assert!(near(z.point[2], 3.0), "half-extent 3 in z: {:?}", z.point);
    }

    /// Any other type makes no shape (0x005314CE skips to the next object with none), and the tree's other objects are
    /// still added.
    #[test]
    fn create_physics_actor_skips_an_object_of_another_type() {
        let mut scene = Collision::new();
        let unknown = object(3, [0.0; 3], [1.0, 1.0, 1.0], [0.0; 3]);
        let sphere = object(0, [0.0, 0.0, 5.0], [1.0, 0.0, 0.0], [0.0; 3]);
        assert_eq!(
            scene.add_trees(&[tree(vec![unknown, sphere], [10.0, 0.0, 0.0], 0.0, 1.0)]),
            1
        );
        assert!(scene.cast([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], u32::MAX).is_none());
        assert!(scene.cast([0.0, 0.0, 5.0], [20.0, 0.0, 5.0], u32::MAX).is_some());
    }

    /// The shape's pose: its position times the scale (0x005315D9-0x00531618), turned by `FromYawPitchRoll` 0x0052E6D0
    /// of its three angles in degrees, in order (0x00531622-0x0053165E): a rotation about x of the first, then y of the
    /// second, then z of the third, as R_x R_y R_z. The position is not turned by the angles.
    #[test]
    fn create_physics_actor_poses_each_shape_by_its_scaled_position_and_its_angles() {
        let met_top = |angles: [f32; 3]| {
            let mut scene = Collision::new();
            // Half-extents 2 in x, 0.5 in y and z, its centre 2.5 * 2 = 5 up.
            let slab = object(2, [0.0, 0.0, 2.5], [1.0, 0.25, 0.25], angles);
            scene.add_trees(&[tree(vec![slab], [10.0, 0.0, 0.0], 0.0, 2.0)]);
            scene
                .cast([10.0, 0.0, 20.0], [10.0, 0.0, -20.0], TREE_MASK)
                .map(|h| h.point[2])
        };
        let flat = met_top([0.0; 3]).expect("the slab is met");
        assert!(near(flat, 5.5), "centre at the scaled position, 5: top at {flat}");
        // R_x(90) R_z(90): x to y, then y to z, so the long side stands along z.
        let xz = met_top([90.0, 0.0, 90.0]).expect("met");
        assert!(near(xz, 7.0), "x then z turns the long side up: top at {xz}");
        // R_y(90) R_z(90): x to y, which R_y leaves: the long side lies along y.
        let yz = met_top([0.0, 90.0, 90.0]).expect("met");
        assert!(near(yz, 5.5), "y then z leaves it lying: top at {yz}");
        // R_y(90) alone: x to -z, standing.
        let y = met_top([0.0, 90.0, 0.0]).expect("met");
        assert!(near(y, 7.0), "y turns the long side up: top at {y}");
    }

    /// The capsule's inner pose (0x0052D380) is under the object's: it rises from the scaled position, by the scaled
    /// radius and height.
    #[test]
    fn create_physics_actor_stands_a_capsule_on_its_scaled_position() {
        let mut scene = Collision::new();
        let capsule = object(1, [0.0, 0.0, 1.0], [0.5, 1.0, 0.0], [0.0; 3]);
        scene.add_trees(&[tree(vec![capsule], [10.0, 0.0, 0.0], 0.0, 2.0)]);
        // Base at 1 * 2 = 2, radius 1, height 2: from 2 to 2 + 1 + 2 + 1 = 6.
        let bottom = scene
            .cast([10.0, 0.0, -20.0], [10.0, 0.0, 20.0], TREE_MASK)
            .expect("met from below");
        assert!(near(bottom.point[2], 2.0), "bottom at 2: {:?}", bottom.point);
        let top = scene
            .cast([10.0, 0.0, 20.0], [10.0, 0.0, -20.0], TREE_MASK)
            .expect("met from above");
        assert!(near(top.point[2], 6.0), "top at 6: {:?}", top.point);
    }

    /// Every shape's mask is 0x01001020 (0x0053167B): a ray sharing any of its bits meets it, one sharing none does
    /// not.
    #[test]
    fn create_physics_actor_gives_every_shape_the_trees_mask() {
        let mut scene = Collision::new();
        let objects = vec![
            object(0, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3]),
            object(1, [0.0, 0.0, 3.0], [1.0, 1.0, 0.0], [0.0; 3]),
            object(2, [0.0, 0.0, 8.0], [1.0, 1.0, 1.0], [0.0; 3]),
        ];
        scene.add_trees(&[tree(objects, [10.0, 0.0, 0.0], 0.0, 1.0)]);
        for z in [0.0, 4.5, 8.0] {
            let hit = scene.cast([0.0, 0.0, z], [20.0, 0.0, z], TREE_MASK).expect("met");
            assert_eq!(hit.bits0, TREE_MASK, "at z {z}");
            for bit in [0x20, 0x1000, 0x0100_0000, 0x1024] {
                assert!(
                    scene.cast([0.0, 0.0, z], [20.0, 0.0, z], bit).is_some(),
                    "mask {bit:#x} at z {z}"
                );
            }
            assert!(
                scene.cast([0.0, 0.0, z], [20.0, 0.0, z], 0x4).is_none(),
                "mask 0x4 at z {z}"
            );
            assert!(
                scene.cast([0.0, 0.0, z], [20.0, 0.0, z], !TREE_MASK).is_none(),
                "the other bits at z {z}"
            );
        }
    }

    /// The actor stands at the instance's place (+0x20..+0x28, 0x005316C1), turned about z by its heading in radians
    /// (`FromYawPitchRoll(0, 0, yaw)` 0x005316A3): an object's offset turns with it.
    #[test]
    fn create_physics_actor_places_the_actor_at_the_instance_turned_by_its_heading() {
        let mut scene = Collision::new();
        let sphere = object(0, [2.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0; 3]);
        scene.add_trees(&[tree(vec![sphere], [10.0, 5.0, 1.0], std::f32::consts::FRAC_PI_2, 1.0)]);
        // The offset (2, 0, 0) turned a quarter: (0, 2, 0), so the centre is (10, 7, 1).
        let hit = scene
            .cast([0.0, 7.0, 1.0], [20.0, 7.0, 1.0], TREE_MASK)
            .expect("met at y 7");
        assert!(near(hit.point[0], 9.5), "centre at x 10: {:?}", hit.point);
        assert!(
            scene.cast([0.0, 5.0, 1.0], [20.0, 5.0, 1.0], TREE_MASK).is_none(),
            "not at the unturned (12, 5)"
        );
        assert!(
            scene.cast([0.0, 7.0, 1.4], [20.0, 7.0, 1.4], TREE_MASK).is_some(),
            "radius 0.5 about z 1"
        );
        assert!(
            scene.cast([0.0, 7.0, 0.4], [20.0, 7.0, 0.4], TREE_MASK).is_none(),
            "raised by the instance's z: not down to 0.5 below it"
        );
    }

    /// Every object of the tree goes into the one actor (the loop 0x00531499-0x0053169B): the shapes added are the
    /// objects of types 0 to 2, across all trees.
    #[test]
    fn create_physics_actor_adds_every_object_of_every_tree() {
        let mut scene = Collision::new();
        let objects = vec![
            object(0, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3]),
            object(1, [0.0, 0.0, 3.0], [1.0, 1.0, 0.0], [0.0; 3]),
            object(7, [0.0, 0.0, 7.0], [1.0, 1.0, 1.0], [0.0; 3]),
            object(2, [0.0, 0.0, 10.0], [1.0, 1.0, 1.0], [0.0; 3]),
        ];
        let added = scene.add_trees(&[
            tree(objects.clone(), [10.0, 0.0, 0.0], 0.0, 1.0),
            tree(objects, [30.0, 0.0, 0.0], 0.0, 1.0),
        ]);
        assert_eq!(added, 6);
        for (z, met) in [(0.0, true), (4.5, true), (7.0, false), (10.0, true)] {
            let hits = scene.cast_all([0.0, 0.0, z], [40.0, 0.0, z], TREE_MASK, 16);
            let first = hits.iter().any(|h| h.point[0] < 20.0);
            let second = hits.iter().any(|h| h.point[0] > 20.0);
            assert_eq!((first, second), (met, met), "at z {z}: {hits:?}");
        }
    }

    /// GFF4 field flags (DAOLib dao/core/Gff4.h `kList`, `kStruct`) and element types (`Type`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const U8: u32 = 0;
    const U32: u32 = 4;
    const F32: u32 = 8;
    const VECTOR3: u32 = 10;
    const QUATERNION: u32 = 13;
    /// A .phy's labels (DAOLib dao/core/Collision.cpp): a shape's MMHShapeType, rotation (x, y, z, w), position,
    /// MMHShapeCollisionMaskPlaceables and MaskStaticGeometry, its type struct with a box's half-extents and a sphere's
    /// or capsule's radius and a capsule's height, and a node's children.
    const SHAPE_TYPE: u32 = 0x17AA; // 0x00589DFE
    const ROTATION: u32 = 6060;
    const POSITION: u32 = 6061;
    const MASK_PLACEABLES: u32 = 0x17B3; // 0x0058A057
    const MASK_STATIC: u32 = 6069;
    const BOX_DIM: u32 = 6071;
    const RADIUS: u32 = 6072;
    const HEIGHT: u32 = 6073;
    const TYPE_STRUCT: u32 = 0x1B56; // 0x0058A2BF
    const CHILDREN: u32 = 6999;
    /// MMHShapeType's values (DAOLib `collision::Kind`).
    const SPHERE: u32 = 1;
    const BOX: u32 = 2;
    const CAPSULE: u32 = 3;
    /// The groups bits the two mask flags give a shape (DAOLib `kPlaceables`, `kStaticGeometry`), and one neither
    /// gives.
    const PLACEABLES: u32 = 0x4;
    const STATIC_GEOMETRY: u32 = 0x20;
    const CREATURES: u32 = 0x10;
    /// No turn, and a quarter turn about z (x to y), as quaternions (x, y, z, w).
    const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    const QUARTER_Z: [f32; 4] = [
        0.0,
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    ];

    /// One shape of a test .phy: its type, its groups bit (PLACEABLES or STATIC_GEOMETRY), its position and rotation in
    /// the model, a box's half-extents, and a sphere's or capsule's radius and a capsule's height.
    #[derive(Clone, Copy)]
    struct Part {
        kind: u32,
        bit: u32,
        position: [f32; 3],
        rotation: [f32; 4],
        dims: [f32; 3],
        radius: f32,
        height: f32,
    }

    /// An unturned box of the half-extents `dims` at `position`.
    fn box_part(bit: u32, position: [f32; 3], dims: [f32; 3]) -> Part {
        Part {
            kind: BOX,
            bit,
            position,
            rotation: UNTURNED,
            dims,
            radius: 0.0,
            height: 0.0,
        }
    }

    /// A sphere (`height` unused) or capsule of the placeables' bit at `position`.
    fn round_part(kind: u32, position: [f32; 3], radius: f32, height: f32) -> Part {
        Part {
            kind,
            bit: PLACEABLES,
            position,
            rotation: UNTURNED,
            dims: [0.0; 3],
            radius,
            height,
        }
    }

    /// A model's .phy as the game lays a GFF4 file out: the header, the templates (label, field count, fields' offset,
    /// size), their fields (id, type | flags << 16, offset), then the data: the top node, whose children list holds
    /// `parts` in order, each a `shap` with its type struct in place.
    fn phy(parts: &[Part]) -> Vec<u8> {
        type Field = (u32, u32, u32);
        let node: &[Field] = &[(CHILDREN, 1 | ((LIST | STRUCT) << 16), 0)];
        let shap: &[Field] = &[
            (SHAPE_TYPE, U32, 0),
            (MASK_PLACEABLES, U8, 4),
            (MASK_STATIC, U8, 5),
            (POSITION, VECTOR3, 8),
            (ROTATION, QUATERNION, 20),
            (TYPE_STRUCT, 2 | (STRUCT << 16), 36),
        ];
        let size: &[Field] = &[(BOX_DIM, VECTOR3, 0), (RADIUS, F32, 12), (HEIGHT, F32, 16)];
        let templates: [(&[u8; 4], u32, &[Field]); 3] = [(b"node", 4, node), (b"shap", 56, shap), (b"boxs", 20, size)];

        let mut b = b"GFF V4.0PC  PHY V1.0".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in list {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());

        // The top node: its children list's offset in the data, then the list: its count and the shapes in place.
        b.extend_from_slice(&4u32.to_le_bytes());
        b.extend_from_slice(&(parts.len() as u32).to_le_bytes());
        for p in parts {
            b.extend_from_slice(&p.kind.to_le_bytes());
            b.extend_from_slice(&[u8::from(p.bit == PLACEABLES), u8::from(p.bit == STATIC_GEOMETRY), 0, 0]);
            let floats = p
                .position
                .iter()
                .chain(&p.rotation)
                .chain(&p.dims)
                .chain([&p.radius, &p.height]);
            for f in floats {
                b.extend_from_slice(&f.to_le_bytes());
            }
        }
        b
    }

    /// `parts` added to `scene` as one placeable at `at` turned by `turn` (x, y, z, w); its id.
    fn placeable(scene: &mut Collision, parts: &[Part], at: [f32; 3], turn: [f32; 4]) -> u32 {
        scene
            .add_prop(&phy(parts), &[], at, turn)
            .expect("the placeable's shapes")
    }

    /// Whenever a ray that asks for the edge angle hits a capsule, the report shall measure the ray's point nearest the
    /// capsule's centre along the capsule's axis, divide it by the ray's end measured the same way, hold the quotient
    /// to the capsule's height either way, and answer the sphere edge angle about the axis' point there.
    /// [RaycastReportAll::onHit 0x00828400: the quotient 0x00828844-0x008288C0, AngleToSphereEdgeDegrees 0x008220D0]
    #[test]
    fn a_capsules_edge_angle_divides_by_the_rays_end_along_the_axis() {
        type V = [f32; 3];
        let minus = |a: V, b: V| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let plus = |a: V, b: V| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
        let times = |a: V, k: f32| [a[0] * k, a[1] * k, a[2] * k];
        let dot = |a: V, b: V| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let unit = |a: V| times(a, 1.0 / dot(a, a).sqrt());
        let (radius, height) = (0.5_f32, 4.0_f32);
        let mut scene = Collision::new();
        placeable(
            &mut scene,
            &[round_part(CAPSULE, [0.0; 3], radius, height)],
            [0.0; 3],
            UNTURNED,
        );
        // A .phy capsule stands on its shape's position: its own y is the model's -z and its centre is its radius and
        // half its height above the position (core's `LocalPoseOf`). The ray crosses it off its centre, and ends two
        // metres along the axis from the centre.
        let (start, end): (V, V) = ([-5.0, 0.3, 1.5], [5.0, 0.3, 0.5]);
        let (centre, axis): (V, V) = ([0.0, 0.0, radius + height / 2.0], [0.0, 0.0, -1.0]);
        let d = minus(end, start);
        let nearest = |to: V| plus(start, times(d, dot(minus(to, start), d) / dot(d, d)));
        let along = dot(minus(nearest(centre), centre), axis) / dot(minus(end, centre), axis);
        assert!(
            along > -height && along < height,
            "the quotient is within the height here"
        );
        let on_axis = plus(centre, times(axis, along));
        let edge = plus(on_axis, times(unit(minus(nearest(on_axis), on_axis)), radius));
        let want = dot(unit(minus(edge, start)), unit(d))
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees();
        let hit = scene.cast(start, end, PLACEABLES).expect("the ray hits the capsule");
        assert!(
            (hit.edge_angle - want).abs() < 1e-3,
            "{} against {want}",
            hit.edge_angle
        );
        // Without the division the axis' point is the nearest point's own y, and the angle another.
        let undivided = plus(centre, times(axis, dot(minus(nearest(centre), centre), axis)));
        let other_edge = plus(undivided, times(unit(minus(nearest(undivided), undivided)), radius));
        let other = dot(unit(minus(other_edge, start)), unit(d))
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees();
        assert!((other - want).abs() > 1e-2, "the case tells the two apart");
    }

    /// More GFF4 field flags and element types (DAOLib dao/core/Gff4.h), beside the ones above.
    const REFERENCE: u32 = 0x2000;
    const GENERIC: u32 = 0xFFFF;
    const T_STRING: u32 = 14;
    /// A string's or a list's slot that holds none.
    const NULL: u32 = 0xFFFF_FFFF;

    /// The fields of a `.mmh` node `ReadPHYShape` 0x00589DB0's callers read (a `.phy` shape's are above).
    const MMH_NAME: u32 = 6000;
    const MODEL_MESH_FILE: u32 = 6005;
    /// MMHNodeSoundMaterial, which the loader keeps as the node blueprint's byte +0x108 (0x00595701, 0x00595747).
    const NODE_SOUND_MATERIAL: u32 = 6330;

    /// A struct template of a test file: its label, its fields (id, type | flags << 16, offset) and its size.
    type Template = (&'static [u8; 4], Vec<(u32, u32, u32)>, u32);

    /// A GFF4 file of the given type, templates and data, as the game lays one out.
    fn gff4(kind: [u8; 4], templates: &[Template], data: &[u8]) -> Vec<u8> {
        let mut file = b"GFF V4.0PC  ".to_vec();
        file.extend_from_slice(&kind);
        file.extend_from_slice(b"V1.0");
        file.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, list, size) in templates {
            file.extend_from_slice(*label);
            file.extend_from_slice(&(list.len() as u32).to_le_bytes());
            file.extend_from_slice(&(fields_at as u32).to_le_bytes());
            file.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in list {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        file.extend_from_slice(&fields);
        let data_at = file.len() as u32;
        file[24..28].copy_from_slice(&data_at.to_le_bytes());
        file.extend_from_slice(data);
        file
    }

    /// A root's data whose one field is a list of one child, of template 1, which follows it at 16.
    fn root_of_one_child(root: &[u32]) -> Vec<u8> {
        let mut data = Vec::new();
        for word in root {
            data.extend_from_slice(&word.to_le_bytes());
        }
        let list = data.len() as u32;
        let child = list + 12;
        for word in [1, 1 | (STRUCT << 16), child] {
            data.extend_from_slice(&word.to_le_bytes());
        }
        data
    }

    /// A `.phy` of one box, 1 m each way, in the Placeables group.
    fn box_phy() -> Vec<u8> {
        let templates: Vec<Template> = vec![
            (b"root", vec![(CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 0)], 4),
            (
                b"shap",
                vec![
                    (SHAPE_TYPE, U32, 0),
                    (MASK_PLACEABLES, U8, 4),
                    (TYPE_STRUCT, 2 | (STRUCT << 16), 5),
                ],
                17,
            ),
            (b"kind", vec![(BOX_DIM, VECTOR3, 0)], 12),
        ];
        let mut data = root_of_one_child(&[4]);
        data.extend_from_slice(&2u32.to_le_bytes());
        data.push(1);
        for f in [1.0f32, 1.0, 1.0] {
            data.extend_from_slice(&f.to_le_bytes());
        }
        gff4(*b"PHY ", &templates, &data)
    }

    /// A `.mmh` of one top node, with the given MMHNodeSoundMaterial byte or without the field.
    fn mmh(sound_material: Option<u8>) -> Vec<u8> {
        let mut node = vec![
            (MMH_NAME, T_STRING, 0),
            (CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 4),
        ];
        if sound_material.is_some() {
            node.push((NODE_SOUND_MATERIAL, U8, 8));
        }
        let templates: Vec<Template> = vec![
            (
                b"MMH ",
                vec![
                    (MODEL_MESH_FILE, T_STRING, 0),
                    (CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 4),
                ],
                8,
            ),
            (b"node", node, 8 + u32::from(sound_material.is_some())),
        ];
        let mut data = root_of_one_child(&[NULL, 8]);
        data.extend_from_slice(&NULL.to_le_bytes());
        data.extend_from_slice(&NULL.to_le_bytes());
        data.extend(sound_material);
        gff4(*b"MMH ", &templates, &data)
    }

    /// A level (`.opf`) of one actor at the origin with one box, 1 m each way, of StaticGeometry: its userProperties
    /// name actor record 0, which is the given one, or there is no record at all.
    fn level(record: Option<[i32; 4]>) -> Collision {
        let xml = r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
            <NxSceneDesc><NxActorDesc hasBody="false" userProperties="0">
            <globalPose>1 0 0 0 1 0 0 0 1 0 0 0</globalPose>
            <NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc><NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>
            </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
        let mut bytes = vec![0; 4];
        bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
        bytes.extend_from_slice(xml.as_bytes());
        bytes.extend_from_slice(&u32::from(record.is_some()).to_le_bytes());
        for value in record.into_iter().flatten() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&0u32.to_le_bytes());
        let total = (bytes.len() as u32).to_le_bytes();
        bytes[..4].copy_from_slice(&total);
        let mut scene = Collision::new();
        assert!(scene.add_level(&bytes).expect("a level") > 0);
        scene
    }

    /// The sound of what a ray straight down at `x` meets under `mask`.
    fn sound_under(scene: &Collision, x: f32, mask: u32) -> i32 {
        scene
            .cast([x, 0.0, 5.0], [x, 0.0, -5.0], mask)
            .expect("the ray meets the box")
            .sound
    }

    /// The sound a ray gets from a scene of one placeable alone: the box with the given model bytes.
    fn placeable_sound(mmh: &[u8]) -> i32 {
        let mut scene = Collision::new();
        scene
            .add_prop(&box_phy(), mmh, [0.0; 3], [0.0, 0.0, 0.0, 1.0])
            .expect("the box");
        sound_under(&scene, 0.0, PLACEABLES)
    }

    /// `Physics::GetActorSoundMaterial` 0x0081C4F0: an actor whose record has no owner (its +0x4 is 0, 0x0081C511)
    /// gives the record's fourth word, its +0xC (0x0081C54C), whatever the record's other words are.
    #[test]
    fn get_actor_sound_material_of_a_level_actor_is_its_records_fourth_word() {
        assert_eq!(sound_under(&level(Some([-1, 0, 7, 9])), 0.0, STATIC_GEOMETRY), 9);
        assert_eq!(sound_under(&level(Some([-1, 0, 1101, 15])), 0.0, STATIC_GEOMETRY), 15);
        assert_eq!(sound_under(&level(Some([-1, 0, 7, 0])), 0.0, STATIC_GEOMETRY), 0);
        // No clamp on this path: the word is returned as it is.
        assert_eq!(sound_under(&level(Some([-1, 0, 7, -3])), 0.0, STATIC_GEOMETRY), -3);
    }

    /// `Physics::GetActorSoundMaterial` 0x0081C4F0: an actor with no record (its +0x4 is 0, 0x0081C4F9) gives 0
    /// (0x0081C551).
    #[test]
    fn get_actor_sound_material_of_an_actor_with_no_record_is_zero() {
        assert_eq!(sound_under(&level(None), 0.0, STATIC_GEOMETRY), 0);
    }

    /// `Physics::GetActorSoundMaterial` 0x0081C4F0: an actor whose record has an owner gives the owner's model
    /// Object's +0x2F0 (0x0081C517-0x0081C546, `GetSoundMaterial` 0x005429C0), which `CacheSoundMaterial` 0x00543E70
    /// takes from the top node's blueprint byte, widened without its sign (MOVZX, 0x00543EA0): 200 stays 200. A top
    /// node without the field leaves the byte 0.
    #[test]
    fn get_actor_sound_material_of_a_placeable_is_its_models_sound_material() {
        assert_eq!(placeable_sound(&mmh(Some(7))), 7);
        assert_eq!(placeable_sound(&mmh(Some(1))), 1);
        assert_eq!(placeable_sound(&mmh(Some(200))), 200);
        assert_eq!(placeable_sound(&mmh(Some(0))), 0);
        assert_eq!(placeable_sound(&mmh(None)), 0);
    }

    /// `GetSoundMaterial` 0x005429C0 answers false for a negative +0x2F0 (0x005429C8) and leaves the caller's slot
    /// unwritten, so `GetActorSoundMaterial` gives the 0 it set first (0x0081C51A). The cache is only ever written
    /// unsigned (MOVZX, 0x00543EA0), and a model with no top node never caches one (0x00543E78): its placeable gives 0.
    #[test]
    fn get_sound_material_of_a_model_with_no_top_node_is_zero() {
        let templates: Vec<Template> = vec![(
            b"MMH ",
            vec![
                (MODEL_MESH_FILE, T_STRING, 0),
                (CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 4),
            ],
            8,
        )];
        let mut data = NULL.to_le_bytes().to_vec();
        data.extend_from_slice(&NULL.to_le_bytes());
        assert_eq!(placeable_sound(&gff4(*b"MMH ", &templates, &data)), 0);
    }

    /// `Physics::GetActorSoundMaterial` 0x0081C4F0: an owner with no model Object (either lookup null, 0x0081C52B,
    /// 0x0081C538) leaves the result the 0 it was set to (0x0081C51A).
    #[test]
    fn get_actor_sound_material_of_a_placeable_with_no_model_is_zero() {
        assert_eq!(placeable_sound(&[]), 0);
        assert_eq!(placeable_sound(b"not a model"), 0);
    }

    /// `Physics::GetActorSoundMaterial` 0x0081C4F0 is asked for the actor of the shape the ray met
    /// (`RaycastReportClosest::onHit` 0x00821F10): in one scene the level's box answers with its record's word and
    /// the placeable's with its model's material, neither with the other's.
    #[test]
    fn get_actor_sound_material_is_of_the_actor_the_ray_met() {
        let mut scene = level(Some([-1, 0, 7, 9]));
        let prop = scene
            .add_prop(&box_phy(), &mmh(Some(4)), [10.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0])
            .expect("the box");
        let both = STATIC_GEOMETRY | PLACEABLES;
        let level_hit = scene
            .cast([0.0, 0.0, 5.0], [0.0, 0.0, -5.0], both)
            .expect("the level's box");
        assert_eq!((level_hit.prop, level_hit.sound), (None, 9));
        let prop_hit = scene
            .cast([10.0, 0.0, 5.0], [10.0, 0.0, -5.0], both)
            .expect("the placeable's box");
        assert_eq!((prop_hit.prop, prop_hit.sound), (Some(prop), 4));
    }

    /// A sphere of radius 1 per centre, each a tree of its own (static shapes of the trees' mask).
    fn spheres(scene: &mut Collision, centres: &[[f32; 3]]) {
        let trees: Vec<TreeActor> = centres
            .iter()
            .map(|&at| tree(vec![object(0, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 3])], at, 0.0, 1.0))
            .collect();
        assert_eq!(scene.add_trees(&trees), centres.len());
    }

    /// `PhysicsScene::RaycastAllRay` 0x0082E830 puts the caller's mask into the first word of the scene's groups mask
    /// (0x0082E8F4, the other words 0) under the AND filter (`PushFilter` 0x0082E904): a shape is reported when its
    /// bits share a bit with the mask, and not when they share none, though it lies across the ray.
    #[test]
    fn raycast_all_ray_reports_only_the_shapes_whose_bits_share_one_with_the_mask() {
        let mut scene = Collision::new();
        spheres(&mut scene, &[[10.0, 0.0, 0.0]]);
        let prop = placeable(
            &mut scene,
            &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
            [20.0, 0.0, 0.0],
            UNTURNED,
        );
        let cast = |mask| scene.cast_all_front([0.0; 3], [40.0, 0.0, 0.0], mask, 8);

        let trees = cast(STATIC_GEOMETRY);
        assert_eq!(trees.len(), 1, "only the tree has 0x20: {trees:?}");
        assert_eq!((trees[0].prop, trees[0].bits0), (None, TREE_MASK));
        let props = cast(PLACEABLES);
        assert_eq!(props.len(), 1, "only the placeable has 0x4: {props:?}");
        assert_eq!(props[0].prop, Some(prop));
        assert_eq!(cast(STATIC_GEOMETRY | PLACEABLES).len(), 2);
        assert!(
            cast(CREATURES).is_empty(),
            "a mask neither shares a bit with meets nothing"
        );
    }

    /// `PhysicsScene::RaycastAllRay` 0x0082E830 asks for shapesType 3 (static and dynamic, 0x0082E931) in every group
    /// (-1, 0x0082E92F): one ray reports the level's static box and a placeable's shape both.
    #[test]
    fn raycast_all_ray_reports_the_levels_shapes_and_the_placeables_both() {
        let mut scene = level(None);
        let prop = placeable(
            &mut scene,
            &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
            [10.0, 0.0, 0.0],
            UNTURNED,
        );
        let hits = scene.cast_all_front([-20.0, 0.0, 0.0], [40.0, 0.0, 0.0], STATIC_GEOMETRY | PLACEABLES, 8);
        let mut owners: Vec<Option<u32>> = hits.iter().map(|h| h.prop).collect();
        owners.sort();
        assert_eq!(owners, vec![None, Some(prop)], "{hits:?}");
    }

    /// `PhysicsScene::RaycastAllRay` 0x0082E830 casts from the origin along the direction with maxDist FLT_MAX (the
    /// float at 0x00AF0D18, 0x0082E913): a shape kilometres out, past any level, is still reported on a ray as long as
    /// the cursor's, and one behind the origin is not. (Kept within 8 km: the cast steps past each hit by a millimetre,
    /// which a float still resolves there.)
    #[test]
    fn raycast_all_ray_reaches_far_ahead_and_not_behind() {
        let mut scene = Collision::new();
        spheres(&mut scene, &[[-10.0, 0.0, 0.0], [5_000.0, 0.0, 0.0]]);
        let hits = scene.cast_all_front([0.0; 3], [100_000.0, 0.0, 0.0], TREE_MASK, 8);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!((hits[0].point[0] - 4_999.0).abs() < 0.1, "the far sphere: {hits:?}");
    }

    /// `PhysicsScene::RaycastAllRay` 0x0082E830 is raycastAllShapes (scene slot 0x1B8, 0x0082E93D): every shape the
    /// ray meets under the mask is reported, not only the nearest.
    #[test]
    fn raycast_all_ray_reports_every_shape_the_ray_meets() {
        let mut scene = Collision::new();
        spheres(&mut scene, &[[10.0, 0.0, 0.0], [20.0, 0.0, 0.0], [30.0, 0.0, 0.0]]);
        let hits = scene.cast_all_front([0.0; 3], [40.0, 0.0, 0.0], TREE_MASK, 8);
        let mut met: Vec<f32> = hits.iter().map(|h| h.point[0].round()).collect();
        met.sort_by(f32::total_cmp);
        assert_eq!(met, vec![9.0, 19.0, 29.0], "{hits:?}");
    }

    /// The height in z of the capsule `PhysicsScene::SweepCapsule` 0x0082F600 sweeps: the start plus (0, 0, the float
    /// at 0x00AE7BD8) is its second end (0x0082F694-0x0082F6AE).
    const SWEEP_CAPSULE_HEIGHT: f32 = 0.1;
    /// The camera's capsule radius (the pull-in's 0.25, 0x006C3710).
    const SWEEP_RADIUS: f32 = 0.25;

    /// The centre the camera's sweep from the origin along x to `to_x` makes of its nearest hit, under `mask`.
    fn swept_along_x(scene: &Collision, to_x: f32, radius: f32, mask: u32) -> Option<[f32; 3]> {
        scene.sweep_capsule([0.0; 3], [to_x, 0.0, 0.0], radius, SWEEP_CAPSULE_HEIGHT, mask)
    }

    fn near3(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| near(*x, y))
    }

    /// `PhysicsScene::SweepCapsule` 0x0082F600: the capsule runs from the start up to the start plus (0, 0, 0.1)
    /// (0x0082F6AE), of the radius passed (0x0082F76A): a sphere 1.2 above its top end and one 1.2 below its bottom end
    /// are within 1.25 and touched, ones 1.3 off are not.
    #[test]
    fn sweep_capsule_sweeps_a_capsule_from_the_start_up_by_its_height() {
        for (z, touched) in [(1.3, true), (1.4, false), (-1.2, true), (-1.3, false)] {
            let mut scene = Collision::new();
            spheres(&mut scene, &[[10.0, 0.0, z]]);
            assert_eq!(
                swept_along_x(&scene, 20.0, SWEEP_RADIUS, TREE_MASK).is_some(),
                touched,
                "a sphere at z {z}"
            );
        }
    }

    /// `PhysicsScene::SweepCapsule` 0x0082F600: the radius is the caller's (0x0082F76A): a wider capsule stops sooner
    /// against the same sphere, at 10 - 1 - radius.
    #[test]
    fn sweep_capsule_is_of_the_radius_passed() {
        let mut scene = Collision::new();
        spheres(&mut scene, &[[10.0, 0.0, 0.0]]);
        for radius in [SWEEP_RADIUS, 0.5] {
            let centre = swept_along_x(&scene, 20.0, radius, TREE_MASK).expect("the sphere");
            assert!(near3(centre, [9.0 - radius, 0.0, 0.0]), "radius {radius}: {centre:?}");
        }
    }

    /// `PhysicsScene::SweepCapsule` 0x0082F600 moves the capsule along end - start (0x0082F7F2): a shape behind the
    /// start or past the end is not touched, and an end at the start sweeps nowhere.
    #[test]
    fn sweep_capsule_moves_along_end_less_start() {
        let mut scene = Collision::new();
        spheres(&mut scene, &[[-10.0, 0.0, 0.0], [30.0, 0.0, 0.0]]);
        assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, TREE_MASK).is_none());
        assert!(swept_along_x(&scene, 0.0, SWEEP_RADIUS, TREE_MASK).is_none());
        let back = scene
            .sweep_capsule(
                [0.0; 3],
                [-20.0, 0.0, 0.0],
                SWEEP_RADIUS,
                SWEEP_CAPSULE_HEIGHT,
                TREE_MASK,
            )
            .expect("the sphere behind, swept toward");
        assert!(near3(back, [-8.75, 0.0, 0.0]), "{back:?}");
    }

    /// `PhysicsScene::SweepCapsule` 0x0082F600 puts the caller's mask in the sweep's groups mask (0x0082F7EF): a shape
    /// is touched when its bits share one with the mask and not otherwise, though it lies in the way.
    #[test]
    fn sweep_capsule_touches_only_the_shapes_the_mask_meets() {
        let mut scene = Collision::new();
        spheres(&mut scene, &[[10.0, 0.0, 0.0]]);
        assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, STATIC_GEOMETRY).is_some());
        assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, CREATURES).is_none());
        assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, PLACEABLES).is_none());
        placeable(
            &mut scene,
            &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
            [5.0, 0.0, 0.0],
            UNTURNED,
        );
        let prop = swept_along_x(&scene, 20.0, SWEEP_RADIUS, PLACEABLES).expect("the placeable");
        assert!(near3(prop, [3.75, 0.0, 0.0]), "{prop:?}");
        let tree = swept_along_x(&scene, 20.0, SWEEP_RADIUS, STATIC_GEOMETRY).expect("the tree");
        assert!(
            near3(tree, [8.75, 0.0, 0.0]),
            "the placeable is not in the way: {tree:?}"
        );
    }

    /// `PhysicsScene::SweepCapsule` 0x0082F600 sweeps static and dynamic shapes and reports every hit (flags 0xB,
    /// 0x0082F80C): the level's shapes and a placeable's both, from which the camera's caller (0x006490B0) takes the
    /// nearest, whichever was added first.
    #[test]
    fn sweep_capsule_reports_the_levels_shapes_and_the_placeables_both() {
        let both = STATIC_GEOMETRY | PLACEABLES;
        let mut scene = Collision::new();
        spheres(&mut scene, &[[20.0, 0.0, 0.0]]);
        placeable(
            &mut scene,
            &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
            [10.0, 0.0, 0.0],
            UNTURNED,
        );
        let centre = swept_along_x(&scene, 40.0, SWEEP_RADIUS, both).expect("the placeable, nearer");
        assert!(near3(centre, [8.75, 0.0, 0.0]), "{centre:?}");

        let mut scene = Collision::new();
        spheres(&mut scene, &[[10.0, 0.0, 0.0]]);
        placeable(
            &mut scene,
            &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
            [20.0, 0.0, 0.0],
            UNTURNED,
        );
        let centre = swept_along_x(&scene, 40.0, SWEEP_RADIUS, both).expect("the tree, nearer");
        assert!(near3(centre, [8.75, 0.0, 0.0]), "{centre:?}");
    }

    /// `PhysicsScene::SweepCapsule` 0x0082F600 reports every shape it touches, not only the first in the scene
    /// (flags 0xB, 0x0082F80C): of three spheres in a row the nearest is the one the camera's caller is given.
    #[test]
    fn sweep_capsule_reports_every_shape_it_touches() {
        let mut scene = Collision::new();
        spheres(&mut scene, &[[30.0, 0.0, 0.0], [20.0, 0.0, 0.0], [10.0, 0.0, 0.0]]);
        let centre = swept_along_x(&scene, 40.0, SWEEP_RADIUS, TREE_MASK).expect("a sphere");
        assert!(near3(centre, [8.75, 0.0, 0.0]), "{centre:?}");
    }

    /// `PhysicsScene::SweepCapsule` 0x0082F600 reports each hit's contact (+0x18) and normal (+0x24)
    /// (0x0082F913-0x0082F967), which the camera's caller makes contact + normal * radius: the centre of the capsule
    /// where it touched. A sphere off to the side is touched on its flank, the capsule still on its line: (10 -
    /// sqrt(1.25^2 - 1), 0, 0).
    #[test]
    fn sweep_capsule_hit_is_its_contact_and_normal() {
        let mut scene = Collision::new();
        spheres(&mut scene, &[[10.0, 1.0, 0.0]]);
        let centre = swept_along_x(&scene, 20.0, SWEEP_RADIUS, TREE_MASK).expect("the sphere's flank");
        assert!(near3(centre, [9.25, 0.0, 0.0]), "{centre:?}");
    }

    /// `PhysicsScene::SweepCapsule` 0x0082F600 answers whether any hit was recorded (0x0082F9D2): none in an empty
    /// scene or one whose shapes are out of the way.
    #[test]
    fn sweep_capsule_answers_nothing_where_it_touches_nothing() {
        let mut scene = Collision::new();
        assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, u32::MAX).is_none());
        spheres(&mut scene, &[[10.0, 5.0, 0.0]]);
        assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, u32::MAX).is_none());
        assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, TREE_MASK).is_none());
    }

    use super::ControllerMove;

    /// A `.phy` cobj's MMHNodeCollisionObjType (DAOLib dao/core/Collision.cpp `kObjType`) and its two shipped values,
    /// the actor's type (`PhysicsActor` +0x40): 1 kinematic (`IsKinematic` 0x0081F0D0), 2 static (`IsStatic`
    /// 0x0081F0E0).
    const OBJ_TYPE: u32 = 6057;
    const KINEMATIC: u32 = 1;
    const STATIC: u32 = 2;

    /// A GFF4 string as the data holds it: its count of characters, then the characters in UTF-16.
    fn gff_string(text: &str) -> Vec<u8> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut bytes = (units.len() as u32).to_le_bytes().to_vec();
        for unit in units {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    /// A model of collision objects, each a named node's (`name`, its MMHNodeCollisionObjType, its shapes): the `.phy`,
    /// whose top holds a `cobj` for each with its `shap`s, and the `.mmh`, whose top holds a node of each name,
    /// unturned at the model's origin.
    fn model(cobjs: &[(&str, u32, &[Part])]) -> (Vec<u8>, Vec<u8>) {
        let list_of = |template: u32| template | ((LIST | STRUCT) << 16);
        let count = cobjs.len() as u32;

        let templates: Vec<Template> = vec![
            (b"root", vec![(CHILDREN, list_of(1), 0)], 4),
            (
                b"cobj",
                vec![(MMH_NAME, T_STRING, 0), (OBJ_TYPE, U32, 4), (CHILDREN, list_of(2), 8)],
                12,
            ),
            (
                b"shap",
                vec![
                    (SHAPE_TYPE, U32, 0),
                    (MASK_PLACEABLES, U8, 4),
                    (MASK_STATIC, U8, 5),
                    (POSITION, VECTOR3, 8),
                    (ROTATION, QUATERNION, 20),
                    (TYPE_STRUCT, 3 | (STRUCT << 16), 36),
                ],
                56,
            ),
            (
                b"boxs",
                vec![(BOX_DIM, VECTOR3, 0), (RADIUS, F32, 12), (HEIGHT, F32, 16)],
                20,
            ),
        ];
        // The top's list at 4: its count, the cobjs in place (name, type, shapes' list), then each one's name and list.
        let after = 8 + 12 * count;
        let mut heads = Vec::new();
        let mut tail = Vec::new();
        for (name, kind, parts) in cobjs {
            let name_at = after + tail.len() as u32;
            tail.extend(gff_string(name));
            let list_at = after + tail.len() as u32;
            tail.extend_from_slice(&(parts.len() as u32).to_le_bytes());
            for p in *parts {
                tail.extend_from_slice(&p.kind.to_le_bytes());
                tail.extend_from_slice(&[u8::from(p.bit == PLACEABLES), u8::from(p.bit == STATIC_GEOMETRY), 0, 0]);
                let floats = p
                    .position
                    .iter()
                    .chain(&p.rotation)
                    .chain(&p.dims)
                    .chain([&p.radius, &p.height]);
                for f in floats {
                    tail.extend_from_slice(&f.to_le_bytes());
                }
            }
            for word in [name_at, *kind, list_at] {
                heads.extend_from_slice(&word.to_le_bytes());
            }
        }
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend_from_slice(&count.to_le_bytes());
        data.extend(heads);
        data.extend(tail);
        let phy = gff4(*b"PHY ", &templates, &data);

        let templates: Vec<Template> = vec![
            (
                b"MMH ",
                vec![(MODEL_MESH_FILE, T_STRING, 0), (CHILDREN, list_of(1), 4)],
                8,
            ),
            (
                b"node",
                vec![
                    (MMH_NAME, T_STRING, 0),
                    (CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 4),
                ],
                8,
            ),
        ];
        // The top: no mesh file, its list at 8: the count, the nodes in place (name, no children), then the names.
        let after = 12 + 8 * count;
        let mut heads = Vec::new();
        let mut tail = Vec::new();
        for (name, _, _) in cobjs {
            for word in [after + tail.len() as u32, NULL] {
                heads.extend_from_slice(&word.to_le_bytes());
            }
            tail.extend(gff_string(name));
        }
        let mut data = NULL.to_le_bytes().to_vec();
        data.extend_from_slice(&8u32.to_le_bytes());
        data.extend_from_slice(&count.to_le_bytes());
        data.extend(heads);
        data.extend(tail);
        (phy, gff4(*b"MMH ", &templates, &data))
    }

    /// The model of `cobjs` added to `scene` as one placeable at `at` turned by `turn`; its id.
    fn modelled(scene: &mut Collision, cobjs: &[(&str, u32, &[Part])], at: [f32; 3], turn: [f32; 4]) -> u32 {
        let (phy, mmh) = model(cobjs);
        scene.add_prop(&phy, &mmh, at, turn).expect("the model's shapes")
    }

    /// A cube of half a metre each way, of the placeables' bit, at `position` in the model.
    fn cube(position: [f32; 3]) -> Part {
        box_part(PLACEABLES, position, [0.5, 0.5, 0.5])
    }

    /// Where a ray along x from far on the low side, at `y` and `z`, first meets a placeable's shape: its x.
    fn met_along_x(scene: &Collision, y: f32, z: f32) -> Option<f32> {
        scene
            .cast([-50.0, y, z], [50.0, y, z], PLACEABLES)
            .map(|hit| hit.point[0])
    }

    fn is_near(met: Option<f32>, x: f32) -> bool {
        met.is_some_and(|m| near(m, x))
    }

    /// `PhysicsActor::SetGlobalPose` 0x0081E860: every NxActor of the PhysicsActor (the loop 0x0081E870-0x0081E90A over
    /// +0x10..+0x14) is given the one pose: each shape under the node is where the node's pose puts it, none left
    /// behind, and the same pose given again leaves them there.
    #[test]
    fn physics_actor_set_global_pose_0x0081e860_poses_every_actor_of_the_node() {
        let mut scene = Collision::new();
        let parts = [
            cube([0.0, 0.0, 0.0]),
            cube([0.0, 0.0, 4.0]),
            round_part(SPHERE, [0.0, 0.0, 8.0], 0.5, 0.0),
        ];
        let prop = modelled(&mut scene, &[("leaf", KINEMATIC, &parts)], [0.0; 3], UNTURNED);
        for z in [0.0, 4.0, 8.0] {
            assert!(is_near(met_along_x(&scene, 0.0, z), -0.5), "at rest, z {z}");
        }
        for _ in 0..2 {
            scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
            for z in [0.0, 4.0, 8.0] {
                let met = met_along_x(&scene, 0.0, z);
                assert!(
                    is_near(met, 9.5),
                    "z {z}: every shape is at the pose, none at rest: {met:?}"
                );
            }
        }
    }

    /// 0x0081E860: a PhysicsActor with no actors (+0x10 null, 0x0081E875, or none in it, 0x0081E885) reaches the scene
    /// with nothing: a node that has no kinematic actor (a static cobj's, a name the model lacks, a placeable that is
    /// not there) moves no shape.
    #[test]
    fn physics_actor_set_global_pose_0x0081e860_of_no_actors_moves_nothing() {
        let mut scene = Collision::new();
        let prop = modelled(&mut scene, &[("wall", STATIC, &[cube([0.0; 3])])], [0.0; 3], UNTURNED);
        assert!(
            scene.prop_nodes(prop).is_empty(),
            "a static cobj's node has no kinematic actor"
        );
        scene.set_prop_node_pose(prop, "wall", UNTURNED, [10.0, 0.0, 0.0]);
        scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
        scene.set_prop_node_pose(prop + 7, "wall", UNTURNED, [10.0, 0.0, 0.0]);
        assert!(is_near(met_along_x(&scene, 0.0, 0.0), -0.5), "the cube is where it was");
    }

    /// 0x0081E860 hands the scene the caller's matrix relaid by `ToNxMat34` 0x00837AE0 (the rotation from elements 0-2,
    /// 4-6, 8-10, the translation from 3, 7, 11) and nothing else: the actor takes the pose's turn and its place, its
    /// shapes keep their own poses under it and their sizes, and a later pose replaces the earlier one and is not
    /// added to it.
    #[test]
    fn physics_actor_set_global_pose_0x0081e860_gives_the_pose_as_it_is() {
        let mut scene = Collision::new();
        let parts = [box_part(PLACEABLES, [0.0; 3], [2.0, 0.5, 0.5]), cube([3.0, 0.0, 0.0])];
        let prop = modelled(&mut scene, &[("leaf", KINEMATIC, &parts)], [0.0; 3], UNTURNED);

        scene.set_prop_node_pose(prop, "leaf", QUARTER_Z, [10.0, 0.0, 0.0]);
        let along_y = scene
            .cast([10.0, -50.0, 0.0], [10.0, 50.0, 0.0], PLACEABLES)
            .expect("the turned box");
        assert!(near(along_y.point[1], -2.0), "its long side lies along y: {along_y:?}");
        assert!(
            is_near(met_along_x(&scene, 0.0, 0.0), 9.5),
            "its short side along x, unscaled"
        );
        assert!(
            is_near(met_along_x(&scene, 3.0, 0.0), 9.5),
            "the cube 3 m along the node's x is carried to its y"
        );
        assert!(met_along_x(&scene, -3.0, 0.0).is_none(), "and not to the other side");

        scene.set_prop_node_pose(prop, "leaf", UNTURNED, [0.0, 0.0, 3.0]);
        assert!(
            is_near(met_along_x(&scene, 0.0, 3.0), -2.0),
            "the new pose alone: unturned again, 3 m up"
        );
        assert!(
            met_along_x(&scene, 0.0, 0.0).is_none(),
            "nothing left of the first pose"
        );
        assert!(met_along_x(&scene, 3.0, 3.0).is_none(), "the cube back on the node's x");
        assert!(met_along_x(&scene, 3.0, 0.0).is_none());
    }

    /// A controller's move of 3 m along x from the origin, in a scene with no floor, against the placeables.
    fn walk_along_x(scene: &mut Collision) -> f32 {
        let movement = ControllerMove {
            centre: [0.0, 0.0, 0.85],
            radius: 0.3,
            height: 0.9,
            motion: [3.0, 0.0, 0.0],
            step_offset: 0.5,
            contact_offset: 0.1,
            slope_limit: 0.5,
            min_distance: 0.001,
            elapsed: 1.0 / 30.0,
            mask: PLACEABLES,
        };
        scene
            .move_controller(movement, &[])
            .expect("the controller moves")
            .centre[0]
    }

    /// 0x0081E860 in a scene that is never stepped (its byte +0xAC clear, 0x0081E88E: `Simulate` 0x0082CCC0 does not
    /// step it, 0x0082CF53) sets each actor to the pose outright (`SetActorGlobalPose` 0x0082C580, applied at once
    /// where no step is in progress, 0x0082C617): the scene the character controller sweeps has the actor at the new
    /// pose on the very next query, with no step between, and no longer where it was.
    #[test]
    fn physics_actor_set_global_pose_0x0081e860_sets_the_actor_at_once_in_an_unstepped_scene() {
        let mut scene = Collision::new();
        let slab = box_part(PLACEABLES, [0.0; 3], [0.2, 5.0, 5.0]);
        let prop = modelled(&mut scene, &[("leaf", KINEMATIC, &[slab])], [0.0; 3], UNTURNED);
        scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
        let free = walk_along_x(&mut scene);
        assert!(free > 2.9, "nothing in the way: {free}");

        // The controller's scene is built now; the actor in it is moved, with no step.
        scene.set_prop_node_pose(prop, "leaf", UNTURNED, [1.5, 0.0, 0.0]);
        let stopped = walk_along_x(&mut scene);
        assert!(
            stopped > 0.5 && stopped < 1.1,
            "stopped before the slab's face at 1.3: {stopped}"
        );
        assert!(is_near(met_along_x(&scene, 0.0, 0.0), 1.3), "a ray meets it there too");

        scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
        let free = walk_along_x(&mut scene);
        assert!(free > 2.9, "the actor has left where it was: {free}");
    }

    /// 0x0081E860 writes nothing of the PhysicsActor itself and calls the scene for its own actors alone: the shapes
    /// keep their size, mask and owner, the placeable its mask and its nodes, and another node's actors and a static
    /// actor stay where they were.
    #[test]
    fn physics_actor_set_global_pose_0x0081e860_changes_only_where_its_own_actors_are() {
        let mut scene = Collision::new();
        let prop = modelled(
            &mut scene,
            &[
                ("leaf", KINEMATIC, &[cube([0.0, 0.0, 0.0])]),
                ("bolt", KINEMATIC, &[cube([0.0, 0.0, 4.0])]),
                ("wall", STATIC, &[cube([0.0, 0.0, 8.0])]),
            ],
            [0.0; 3],
            UNTURNED,
        );
        let nodes = scene.prop_nodes(prop);
        assert_eq!(nodes, ["leaf", "bolt"]);
        let mask = scene.prop_own_mask(prop);
        let before = scene
            .cast([-50.0, 0.0, 0.0], [50.0, 0.0, 0.0], PLACEABLES)
            .expect("the leaf at rest");

        scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
        let near_side = scene
            .cast([-50.0, 0.0, 0.0], [50.0, 0.0, 0.0], PLACEABLES)
            .expect("the leaf, posed");
        let far_side = scene
            .cast([50.0, 0.0, 0.0], [-50.0, 0.0, 0.0], PLACEABLES)
            .expect("the leaf from the other side");
        assert!(
            near(near_side.point[0], 9.5) && near(far_side.point[0], 10.5),
            "its size is kept"
        );
        assert_eq!((near_side.bits0, near_side.prop), (before.bits0, Some(prop)));
        assert!(
            is_near(met_along_x(&scene, 0.0, 4.0), -0.5),
            "another node's actor stays"
        );
        assert!(is_near(met_along_x(&scene, 0.0, 8.0), -0.5), "a static actor stays");
        assert_eq!(scene.prop_own_mask(prop), mask);
        assert_eq!(scene.prop_nodes(prop), nodes);
    }

    /// 0x0081E860 is called by `ObjectNode::UpdateWorldTransform` 0x0055E9D0 with the node's world matrix (0x0055EC33),
    /// which carries its object's place and turn: a node posed in its model stands in the world where the placeable's
    /// place and turn put that pose.
    #[test]
    fn physics_actor_set_global_pose_0x0081e860_takes_the_nodes_pose_in_the_world() {
        let mut scene = Collision::new();
        let prop = modelled(
            &mut scene,
            &[("leaf", KINEMATIC, &[cube([0.0; 3])])],
            [100.0, 0.0, 0.0],
            QUARTER_Z,
        );
        scene.set_prop_node_pose(prop, "leaf", UNTURNED, [5.0, 0.0, 0.0]);
        let met = scene
            .cast([50.0, 5.0, 0.0], [150.0, 5.0, 0.0], PLACEABLES)
            .map(|hit| hit.point[0]);
        assert!(
            is_near(met, 99.5),
            "5 m along the model's x is 5 m along the world's y: {met:?}"
        );
        assert!(
            scene.cast([50.0, 0.0, 0.0], [150.0, 0.0, 0.0], PLACEABLES).is_none(),
            "not at the placeable's own place, nor 5 m along the world's x"
        );
    }
}
