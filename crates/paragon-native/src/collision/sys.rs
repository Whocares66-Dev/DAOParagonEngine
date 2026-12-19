//! The C ABI of `native/paragon_native.h`'s collision scene, field for field.

use super::TreeObject;
use std::ffi::c_char;

/// The opaque scene.
#[repr(C)]
pub struct DlCollision {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DlCollisionHit {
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
pub struct DlTreeInstance {
    pub objects: *const TreeObject,
    pub count: usize,
    pub at: [f32; 3],
    pub yaw: f32,
    pub scale: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DlSweepHit {
    pub t: f32,
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub bits0: u32,
    pub other: i32,
    pub starts_inside: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct DlControllerMove {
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
pub struct DlParsedMesh {
    pub points: *const f32,
    pub point_count: usize,
    pub indices: *const u32,
    pub triangle_count: usize,
}

impl DlParsedMesh {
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
pub struct DlParsedLevelShape {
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
    /// Non-zero: a mesh shape's `NX_MESH_DOUBLE_SIDED`.
    pub double_sided: i32,
    /// The shape's `NxShapeFlag`.
    pub flags: u32,
    /// Non-zero: the shape has a user record.
    pub recorded: i32,
}

/// One placeable shape, posed in its model.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DlParsedPropShape {
    pub kind: u32,
    pub mask: u32,
    pub dimensions: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub local_rotation: [f32; 9],
    pub local_translation: [f32; 3],
    pub mesh: DlParsedMesh,
    pub is_kinematic: i32,
    pub node: *const c_char,
    pub inner_rotation: [f32; 9],
    pub inner_translation: [f32; 3],
}

unsafe extern "C" {
    pub fn dl_last_error() -> *const c_char;
    pub fn dl_collision_new() -> *mut DlCollision;
    pub fn dl_collision_free(collision: *mut DlCollision);
    pub fn dl_collision_add_level_parsed(
        collision: *mut DlCollision,
        meshes: *const DlParsedMesh,
        mesh_count: usize,
        shapes: *const DlParsedLevelShape,
        shape_count: usize,
    ) -> i64;
    pub fn dl_collision_add_prop_parsed(
        collision: *mut DlCollision,
        shapes: *const DlParsedPropShape,
        shape_count: usize,
        at: *const f32,
        turn: *const f32,
        sound_material: i32,
        mesh_cache_key: u64,
    ) -> i64;
    pub fn dl_collision_add_trees(collision: *mut DlCollision, trees: *const DlTreeInstance, count: usize) -> i64;
    pub fn dl_collision_prop_enable(collision: *mut DlCollision, prop: u32, enabled: i32);
    pub fn dl_collision_prop_set_mask(collision: *mut DlCollision, prop: u32, mask: u32, written: i32);
    pub fn dl_collision_prop_set_trigger_margin(collision: *mut DlCollision, prop: u32, margin: f32);
    pub fn dl_collision_prop_set_pose(collision: *mut DlCollision, prop: u32, at: *const f32, turn: *const f32);
    pub fn dl_collision_prop_own_mask(collision: *const DlCollision, prop: u32) -> u32;
    pub fn dl_collision_prop_node_count(collision: *const DlCollision, prop: u32) -> u32;
    pub fn dl_collision_prop_node(collision: *const DlCollision, prop: u32, at: u32) -> *const c_char;
    pub fn dl_collision_prop_set_node_pose(
        collision: *mut DlCollision,
        prop: u32,
        node: *const c_char,
        turn: *const f32,
        at: *const f32,
    );
    pub fn dl_collision_triangle_count(collision: *const DlCollision) -> u64;
    pub fn dl_collision_level_meets(collision: *const DlCollision, mask: u32) -> i32;
    pub fn dl_collision_cast(
        collision: *const DlCollision,
        from: *const f32,
        to: *const f32,
        mask: u32,
        hit: *mut DlCollisionHit,
    ) -> i32;
    pub fn dl_collision_cast_all(
        collision: *const DlCollision,
        from: *const f32,
        to: *const f32,
        mask: u32,
        hits: *mut DlCollisionHit,
        capacity: u32,
    ) -> u32;
    pub fn dl_collision_cast_all_ray(
        collision: *const DlCollision,
        from: *const f32,
        to: *const f32,
        mask: u32,
        hits: *mut DlCollisionHit,
        capacity: u32,
    ) -> u32;
    pub fn dl_collision_room_hits(collision: *const DlCollision, at: *const f32, rooms: *mut i32, capacity: u32)
    -> u32;
    pub fn dl_collision_room_at(collision: *const DlCollision, at: *const f32) -> i32;
    pub fn dl_collision_overlap_capsule(
        collision: *const DlCollision,
        feet: *const f32,
        radius: f32,
        height: f32,
        centre_above: f32,
        mask: u32,
    ) -> i32;
    pub fn dl_collision_overlap_sphere(
        collision: *const DlCollision,
        centre: *const f32,
        radius: f32,
        mask: u32,
    ) -> i32;
    pub fn dl_collision_sweep_capsule(
        collision: *const DlCollision,
        from: *const f32,
        to: *const f32,
        radius: f32,
        height: f32,
        mask: u32,
        hits: *mut DlSweepHit,
        capacity: u32,
    ) -> u32;
    pub fn dl_collision_sweep_first(
        collision: *const DlCollision,
        p0: *const f32,
        height: f32,
        radius: f32,
        motion: *const f32,
        mask: u32,
        others: *const f32,
        count: u32,
        hit: *mut DlSweepHit,
    ) -> i32;
    pub fn dl_collision_sweep_static(
        collision: *const DlCollision,
        centre: *const f32,
        radius: f32,
        motion: *const f32,
        hit: *mut DlSweepHit,
    ) -> i32;
    pub fn dl_collision_controller_move(
        collision: *mut DlCollision,
        movement: *const DlControllerMove,
        others: *const f32,
        count: u32,
        centre: *mut f32,
        flags: *mut u32,
    ) -> i32;
}
