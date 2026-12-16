//! Scene construction, placeable management, and scene inspection methods for [`Collision`].

use super::{Collision, TreeActor, last_error, sys};
use crate::{Error, Result};
use paragon_formats::collision as formats;
use std::ffi::{CStr, CString};
use std::mem::MaybeUninit;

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

/// Whether a placeable shape follows a kinematic model node.
fn is_kinematic_shape(has_hierarchy: bool, shape: &formats::Shape) -> bool {
    has_hierarchy && primitive(shape.kind) && shape.object_type == 1 && !shape.node.is_empty()
}

/// Builds one FFI prop shape descriptor without modifying the cached model.
fn build_parsed_prop_shape(
    shape: &formats::Shape,
    has_hierarchy: bool,
    node_names: &[u8],
    node_cursor: &mut usize,
) -> sys::DlParsedPropShape {
    let kinematic = is_kinematic_shape(has_hierarchy, shape);
    let node_ptr = if kinematic {
        let start = *node_cursor;
        let name = shape.node.split('\0').next().unwrap_or_default();
        *node_cursor += name.len() + 1;
        // SAFETY: `start` begins a NUL-terminated string inside `node_names`, which is immutable for the FFI call.
        unsafe { node_names.as_ptr().add(start).cast() }
    } else {
        std::ptr::null()
    };
    let local = formats::local_pose_of(shape);
    // Its pose under its node: LocalPoseOf without the node's rest frame.
    let inner = if kinematic {
        Collision::prop_inner_pose(shape)
    } else {
        formats::Pose::default()
    };
    sys::DlParsedPropShape {
        kind: shape.kind as u32,
        mask: shape.mask,
        dimensions: shape.dimensions,
        radius: shape.radius,
        height: shape.height,
        local_rotation: local.rotation,
        local_translation: local.translation,
        mesh: sys::DlParsedMesh::of(&shape.mesh),
        is_kinematic: i32::from(kinematic),
        node: node_ptr,
        inner_rotation: inner.rotation,
        inner_translation: inner.translation,
    }
}

impl Collision {
    /// Adds a level's static shapes from its `.opf`; returns how many shapes it made.
    pub fn add_level(&mut self, opf: &[u8]) -> Result<usize> {
        self.add_level_with_navigation(opf, |_, _| false)
    }

    /// As `add_level`, with the level's unpatched navigation cells. Only static boxes with an
    /// open footprint can be floor clutter. The native scene checks physical support after
    /// building its spatial index and uses each moving controller's own step budget.
    pub fn add_level_with_navigation(&mut self, opf: &[u8], walkable: impl Fn(f32, f32) -> bool) -> Result<usize> {
        let Some(physics) = formats::static_physics_of(opf) else {
            return Err(Error("not a static physics collection".into()));
        };
        if !physics.xml && !physics.binary {
            return Err(Error(
                "the static physics stream is neither XML nor NXU's binary form: core read its records alone".into(),
            ));
        }
        let meshes: Vec<sys::DlParsedMesh> = physics.meshes.iter().map(sys::DlParsedMesh::of).collect();
        let shape_capacity: usize = physics.actors.iter().map(|a| a.shapes.len()).sum();
        let mut shapes = Vec::with_capacity(shape_capacity);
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
                let bits = shape.groups_mask[0];
                let [dx, dy, _] = shape.dimensions;
                // Sample the centre and the centres of both halves along each local axis.
                let open = !actor.has_body
                    && shape.kind == formats::Kind::Box
                    && bits
                        & (formats::STATIC_GEOMETRY | formats::NONWALKABLE | formats::WALKABLE | formats::TERRAIN_WALL)
                        == formats::STATIC_GEOMETRY | formats::NONWALKABLE
                    && [[0., 0.], [dx, 0.], [-dx, 0.], [0., dy], [0., -dy]]
                        .into_iter()
                        .all(|[x, y]| {
                            let [x, y, _] = formats::apply(pose, [x * 0.5, y * 0.5, 0.]);
                            walkable(x, y)
                        });
                shapes.push(sys::DlParsedLevelShape {
                    open_footprint: u32::from(open),
                    kind: shape.kind as u32,
                    bits0: bits,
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

    /// Gives the controller the level's walk grid as it is before any placeable's patch: `open` holds `columns` by
    /// `rows` cells of `cell_size` a side, row by row from `base`, true where a creature may stand. A non-walkable
    /// triangle mesh of the level's own static physics that a capsule meets over an open cell, no higher than its
    /// step, then supports the step as the floor does ([`Collision::move_controller`]): the grid is the game's word on
    /// where a creature may stand, cell by cell, where [`Collision::add_level_with_navigation`]'s footprint test
    /// speaks for a whole box alone. The exe's capsule climbs what is no higher than its step, judging a mesh by the
    /// touched triangle's normal (`NxController::move`, DAOLib dev/PATHFINDING.md "moveCharacter"), as PhysX 5 does;
    /// the analytic primitives (a hearth's boxes) and a placeable's shapes (its cells are closed by a patch this grid
    /// does not hold) are left to the rule that keeps capsules off props.
    pub fn set_navigation(
        &mut self,
        base: [f32; 2],
        cell_size: f32,
        columns: u32,
        rows: u32,
        open: impl Fn(u32, u32) -> bool,
    ) -> Result<()> {
        let cells: Vec<u8> = (0..rows)
            .flat_map(|row| (0..columns).map(move |column| (row, column)))
            .map(|(row, column)| u8::from(open(row, column)))
            .collect();
        // SAFETY: `cells` holds columns * rows bytes and lives for this call, which copies them.
        let done = unsafe {
            sys::dl_collision_set_navigation(self.0, base[0], base[1], cell_size, columns, rows, cells.as_ptr())
        };
        if done == 0 { Ok(()) } else { Err(last_error()) }
    }

    /// Adds the static actors the engine makes for SpeedTree trees (`SpeedTreeInstance::CreatePhysicsActor`,
    /// 0x005313E0): each tree's collision objects, scaled and placed as the instance, at mask 0x01001020. The shapes
    /// added.
    pub fn add_trees(&mut self, trees: &[TreeActor]) -> usize {
        const STACK_TREES: usize = 32;
        if trees.is_empty() {
            return 0;
        }
        let mut stack = [MaybeUninit::<sys::DlTreeInstance>::uninit(); STACK_TREES];
        let mut heap;
        let instances = if trees.len() <= STACK_TREES {
            &mut stack[..trees.len()]
        } else {
            heap = Box::<[sys::DlTreeInstance]>::new_uninit_slice(trees.len());
            &mut heap[..]
        };
        for (slot, t) in instances.iter_mut().zip(trees) {
            slot.write(sys::DlTreeInstance {
                objects: t.objects.as_ptr().cast(),
                count: t.objects.len(),
                at: t.at,
                yaw: t.yaw,
                scale: t.scale,
            });
        }
        // SAFETY: every descriptor is initialized and both the slice and its borrowed tree objects live through the call.
        let n = unsafe { sys::dl_collision_add_trees(self.0, instances.as_ptr().cast(), instances.len()) };
        usize::try_from(n).unwrap_or(0)
    }

    /// FNV-1a, 64 bits: a model's `.phy` as the key its cooked meshes are shared under.
    pub fn prop_mesh_key(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, &b| {
            (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }

    /// The shape's pose relative to its node, including the capsule adjustment from `local_pose_of`.
    pub fn prop_inner_pose(shape: &formats::Shape) -> formats::Pose {
        formats::local_pose_of(&formats::Shape {
            kind: shape.kind,
            rotation: shape.rotation,
            position: shape.position,
            radius: shape.radius,
            height: shape.height,
            ..Default::default()
        })
    }

    /// Decode the model's shapes in file order, retaining the hierarchy for actor masks and sound.
    pub fn parse_prop(
        phy: &[u8],
        mmh: &[u8],
    ) -> Option<(Vec<formats::Shape>, Option<paragon_formats::model::Hierarchy>)> {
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
        Some((shapes, hierarchy))
    }

    /// Adds a placeable's shapes from its model's `.phy`, at `at` turned by the quaternion `turn`
    /// (x, y, z, w); its id, none for a model with no shapes. `mmh` is the model's hierarchy (empty for none): each
    /// shape is taken in the frame of the model node it hangs under.
    pub fn add_prop(&mut self, phy: &[u8], mmh: &[u8], at: [f32; 3], turn: [f32; 4]) -> Option<u32> {
        let (shapes, hierarchy) = Self::parse_prop(phy, mmh)?;
        let sound = hierarchy.as_ref().map(|h| i32::from(h.sound_material()));
        self.add_prop_parsed(&shapes, sound, Self::prop_mesh_key(phy), at, turn)
    }

    /// Insert decoded shapes in file order. A model hierarchy supplies its sound material (even zero)
    /// and enables kinematic nodes. Use [`Self::prop_mesh_key`] for unchanged meshes or zero to skip sharing.
    pub fn add_prop_parsed(
        &mut self,
        shapes: &[formats::Shape],
        model_sound: Option<i32>,
        cache_key: u64,
        at: [f32; 3],
        turn: [f32; 4],
    ) -> Option<u32> {
        const STACK_SHAPES: usize = 16;
        if shapes.is_empty() {
            return None;
        }
        let sound_material = model_sound.unwrap_or_default();
        let has_hierarchy = model_sound.is_some();
        // A kinematic shape (cobj MMHNodeCollisionObjType 1 under a model node) follows its node; the native layer
        // lower-cases the name. Pack NUL-terminated names into one flat buffer so static props allocate nothing.
        let mut node_names = Vec::new();
        if has_hierarchy {
            for shape in shapes {
                if is_kinematic_shape(true, shape) {
                    let name = shape.node.split('\0').next().unwrap_or_default();
                    node_names.extend_from_slice(name.as_bytes());
                    node_names.push(0);
                }
            }
        }
        let mut stack = [MaybeUninit::<sys::DlParsedPropShape>::uninit(); STACK_SHAPES];
        let mut heap;
        let parsed = if shapes.len() <= STACK_SHAPES {
            &mut stack[..shapes.len()]
        } else {
            heap = Box::<[sys::DlParsedPropShape]>::new_uninit_slice(shapes.len());
            &mut heap[..]
        };
        let mut node_cursor = 0;
        for (slot, shape) in parsed.iter_mut().zip(shapes) {
            slot.write(build_parsed_prop_shape(
                shape,
                has_hierarchy,
                &node_names,
                &mut node_cursor,
            ));
        }
        debug_assert_eq!(node_cursor, node_names.len());
        // SAFETY: all descriptors are initialized. Their meshes and packed names, along with the pose,
        // stay alive and unchanged through the call. The native layer copies what it keeps.
        let n = unsafe {
            sys::dl_collision_add_prop_parsed(
                self.0,
                parsed.as_ptr().cast(),
                parsed.len(),
                at.as_ptr(),
                turn.as_ptr(),
                sound_material,
                cache_key,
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

    /// Moves a placeable's root pose to `at` turned by quaternion `turn` (x, y, z, w), updating its static and
    /// kinematic shapes and controller-scene actors in place without resetting the scene.
    pub fn set_prop_pose(&mut self, prop: u32, at: [f32; 3], turn: [f32; 4]) {
        unsafe { sys::dl_collision_prop_set_pose(self.0, prop, at.as_ptr(), turn.as_ptr()) }
    }

    /// The OR of a placeable's shapes' own masks, 0 for no such placeable: one actor's groups mask
    /// (`PhysicsActor::GetGroupsMask` 0x0081E6C0) where the shapes are all one node's. The placeable's own (+0x6D8)
    /// is `paragon_assets::physics_object_get_groups_mask`, the first of its node actors' that is not 0.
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
        const STACK_NAME: usize = 128;
        let bytes = node.as_bytes();
        if bytes.contains(&0) {
            return;
        }
        if bytes.len() < STACK_NAME {
            let mut buf = [0u8; STACK_NAME];
            buf[..bytes.len()].copy_from_slice(bytes);
            // SAFETY: `buf` is NUL-terminated and `turn`/`at` are valid for this call.
            unsafe {
                sys::dl_collision_prop_set_node_pose(self.0, prop, buf.as_ptr().cast(), turn.as_ptr(), at.as_ptr());
            }
            return;
        }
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
}
