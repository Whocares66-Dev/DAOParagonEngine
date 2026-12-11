//! What the engine's physics knows of a level and of a placeable, out of the game's files: the shapes a ray between
//! two creatures' eyes meets, each with the mask the ray tests, the room of each piece of the level, capsule and
//! sphere overlap queries, and capsule sweeps.
//!
//! Sources: DAOLib's reading (`src/dao/core/Collision.h`, `Collision.cpp`, and the capsule/triangle overlap and sweep
//! primitives in `RayCast.h`, `RayCast.cpp`).
//!
//! # Level static physics
//!
//! A level's static physics is `<level>.opf` in `packages/core/env/`, or the `.arl`'s `EnvStatPhys` (3744)
//! `EnvStatPhysData` (3745) ([`crate::walk_grid::Grid::collision`]): a `u32` of the file's total length, a `u32` of
//! the stream's length, the stream (either NxuStream2 XML or NXU's binary form for PhysX SDK 272 / 281), then a `u32`
//! count and as many 16-byte actor records, and a `u32` count and as many 12-byte shape records.
//!
//! # Placeable shapes
//!
//! A placeable's shapes are in its model's `<model>.phy`, GFF4 `"PHY "` in `modelhierarchies.erf`: a tree of nodes
//! (`MMHChildren`, 6999) in which each `"cobj"` holds its `"shap"` shapes. Each shape's mask (`bits0`) is built from
//! its `MMHShapeCollisionMask*` flags as the engine builds it (`0x00589DB0`).

mod geometry;
mod placeable;
mod query;
mod static_physics;

#[cfg(test)]
mod tests;

pub use placeable::{cooked_mesh_of, local_pose_of, mask_of, mask_of_struct, shapes_of, shapes_of_with_model};
pub use query::{
    creature_capsule, overlaps_mesh, overlaps_placeable, overlaps_shape, overlaps_sphere, overlaps_static,
    picked_centre, sphere_at, sweep_all_placeable, sweep_all_static, sweep_mesh, sweep_shape, swept_capsule,
};
pub use static_physics::static_physics_of;

// Shape mask bits (`bits0`), as the engine builds them from a `.phy`'s `MMHShapeCollisionMask*` flags.
pub const ITEMS: u32 = 0x1;
pub const CREATURES: u32 = 0x2;
pub const PLACEABLES: u32 = 0x4;
pub const TRIGGERS: u32 = 0x8;
pub const STATIC_GEOMETRY: u32 = 0x20;
pub const WATER: u32 = 0x100;
/// Static geometry that is not `MMHShapeFadeable`.
pub const NOT_FADEABLE: u32 = 0x2000;
pub const TERRAIN_WALL: u32 = 0x10000;
pub const NONWALKABLE: u32 = 0x0100_0000;
pub const WALKABLE: u32 = 0x0200_0000;
/// Set with any other bit.
pub const ANY: u32 = 0x8000_0000;
pub const ALL: u32 = 0xFFFF_FFFF;

/// The mask of the ray between two creatures' eyes (`0x0067C530`): what blocks sight.
pub const SIGHT_MASK: u32 = PLACEABLES | STATIC_GEOMETRY;
/// The mask of the ray cast down from above a creature to find its room.
pub const ROOM_MASK: u32 = STATIC_GEOMETRY;
/// The mask of the overlap query `SetPosition`'s snap asks (`0x006B1600`): placeables, creatures' controllers
/// (`0x10`), static geometry, water, trees (`0x1000`), terrain walls and walkable ground.
pub const PLACEMENT_MASK: u32 = 0x0201_1134;

/// Returns whether a shape of mask `bits0` meets a ray or query of mask `ray_mask`, as the engine's filter tests it.
pub const fn meets(bits0: u32, ray_mask: u32) -> bool {
    (bits0 & ray_mask) != 0
}

/// A 3D point or vector.
pub type Point = [f32; 3];

/// A triangle of three points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Triangle {
    pub a: Point,
    pub b: Point,
    pub c: Point,
}

/// A capsule: the points within `radius` of the segment from `p0` to `p1`. A sphere has `p0 == p1`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Capsule {
    pub p0: Point,
    pub p1: Point,
    pub radius: f32,
}

/// Where a capsule swept along a move first touches a shape (`PhysicsScene::SweepCapsule`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepHit {
    /// Along the move: `0.0` at its start, `1.0` at its end.
    pub t: f32,
    /// On the shape's surface at the touch, as PhysX's contact point is.
    pub point: Point,
    /// Unit normal from the point toward the capsule's segment: out of the surface, toward the capsule.
    pub normal: Point,
    /// Whether the capsule already touched the shape at the start (`t == 0.0`).
    pub starts_inside: bool,
}

impl Default for SweepHit {
    fn default() -> Self {
        Self {
            t: 0.0,
            point: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
            starts_inside: false,
        }
    }
}

/// A shape's kind: `MMHShapeType`'s value in a `.phy`, and the same for an `.opf`'s shape element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Kind {
    #[default]
    Unknown = 0,
    /// `NxSphereShapeDesc`, `sphs`.
    Sphere = 1,
    /// `NxBoxShapeDesc`, `boxs`.
    Box = 2,
    /// `NxCapsuleShapeDesc`, `caps`.
    Capsule = 3,
    /// `cvxs`; seen in no file.
    Convex = 4,
    /// `NxTriangleMeshShapeDesc`, `mshs`.
    Mesh = 5,
}

impl Kind {
    pub const fn from_u32(raw: u32) -> Self {
        match raw {
            1 => Self::Sphere,
            2 => Self::Box,
            3 => Self::Capsule,
            4 => Self::Convex,
            5 => Self::Mesh,
            _ => Self::Unknown,
        }
    }
}

/// A pose as the `.opf` has it: a turn as a 3x3 matrix by rows, then a translation. A point `p` is at
/// `rotation * p + translation`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub rotation: [f32; 9],
    pub translation: Point,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            translation: [0.0; 3],
        }
    }
}

/// Returns `local` placed by `outer`: a shape's `local_pose` by its actor's `global_pose` is the shape's pose in the
/// level.
pub fn compose(outer: Pose, local: Pose) -> Pose {
    let mut rotation = [0.0f32; 9];
    for row in 0..3 {
        for column in 0..3 {
            let mut sum = 0.0f32;
            for k in 0..3 {
                sum += outer.rotation[row * 3 + k] * local.rotation[k * 3 + column];
            }
            rotation[row * 3 + column] = sum;
        }
    }
    Pose {
        rotation,
        translation: apply(outer, local.translation),
    }
}

/// Returns a point placed by a pose.
pub fn apply(pose: Pose, point: Point) -> Point {
    let mut out = [0.0f32; 3];
    for row in 0..3 {
        out[row] = (pose.rotation[row * 3] * point[0])
            + (pose.rotation[row * 3 + 1] * point[1])
            + (pose.rotation[row * 3 + 2] * point[2])
            + pose.translation[row];
    }
    out
}

/// Returns the pose of a turn and a place: a `.phy` shape's `MMHShapeRotation` and `MMHShapePosition`, or a placed
/// object's. `rotation` is a quaternion `(x, y, z, w)` and need not be unit length.
pub fn pose_of(rotation: [f32; 4], position: Point) -> Pose {
    let mut pose = Pose {
        translation: position,
        ..Pose::default()
    };
    let length = ((rotation[0] * rotation[0])
        + (rotation[1] * rotation[1])
        + (rotation[2] * rotation[2])
        + (rotation[3] * rotation[3]))
        .sqrt();
    if length < 1e-6 {
        return pose;
    }
    let x = rotation[0] / length;
    let y = rotation[1] / length;
    let z = rotation[2] / length;
    let w = rotation[3] / length;
    pose.rotation = [
        1.0 - (2.0 * ((y * y) + (z * z))),
        2.0 * ((x * y) - (z * w)),
        2.0 * ((x * z) + (y * w)),
        2.0 * ((x * y) + (z * w)),
        1.0 - (2.0 * ((x * x) + (z * z))),
        2.0 * ((y * z) - (x * w)),
        2.0 * ((x * z) - (y * w)),
        2.0 * ((y * z) + (x * w)),
        1.0 - (2.0 * ((x * x) + (y * y))),
    ];
    pose
}

/// A level's triangle mesh, an `NxTriangleMeshDesc`'s `NxSimpleTriangleMesh`: its points and its triangles' indices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TriangleMesh {
    /// What a shape's `meshData` names.
    pub id: String,
    pub points: Vec<Point>,
    pub triangles: Vec<[u32; 3]>,
}

/// One shape of a level's actor.
#[derive(Clone, Debug, PartialEq)]
pub struct StaticShape {
    pub name: String,
    pub kind: Kind,
    /// A box's half extents.
    pub dimensions: Point,
    /// A sphere's or a capsule's radius.
    pub radius: f32,
    /// A capsule's height, between its caps' centres along its local `y`.
    pub height: f32,
    /// A mesh shape's index in [`StaticPhysics::meshes`]; `-1` for none.
    pub mesh: i32,
    /// In its actor's space.
    pub local_pose: Pose,
    /// The file's group; the engine puts every one in group 5 at load.
    pub group: u32,
    /// `bits0` to `bits3`; `bits0` is what a ray tests.
    pub groups_mask: [u32; 4],
    /// Its record's index, from its actor's `userProperties`; `-1` for none.
    pub record: i32,
}

impl Default for StaticShape {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: Kind::Unknown,
            dimensions: [0.0; 3],
            radius: 0.0,
            height: 0.0,
            mesh: -1,
            local_pose: Pose::default(),
            group: 0,
            groups_mask: [0; 4],
            record: -1,
        }
    }
}

/// One actor of a level: a model placed in it, with its shapes.
#[derive(Clone, Debug, PartialEq)]
pub struct Actor {
    /// e.g. `"Actor_0"`.
    pub id: String,
    /// The model's name, e.g. `"tvi_smwall_01_0.GOB"`.
    pub name: String,
    pub has_body: bool,
    pub global_pose: Pose,
    pub group: u32,
    pub shapes: Vec<StaticShape>,
    /// Its record's index, from its `userProperties`; `-1` for none.
    pub record: i32,
    /// Its record's room id (the `.arl`'s `EnvRoomID`); `-1` without a record.
    pub room: i32,
}

impl Default for Actor {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            has_body: false,
            global_pose: Pose::default(),
            group: 0,
            shapes: Vec::new(),
            record: -1,
            room: -1,
        }
    }
}

/// An actor's record after the stream: what the engine points the actor's `userData` at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActorRecord {
    /// `-1` in every file.
    pub first: i32,
    /// `0` in every file.
    pub second: i32,
    /// The room's `EnvRoomID`.
    pub room: i32,
    /// `0` to `15`: the surface's sound material, a row of `sound_geometry_mat_types`.
    pub sound: i32,
}

impl Default for ActorRecord {
    fn default() -> Self {
        Self {
            first: -1,
            second: 0,
            room: -1,
            sound: 0,
        }
    }
}

/// A shape's record after the stream, as its three words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShapeRecord {
    pub words: [u32; 3],
}

/// A level's static physics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StaticPhysics {
    /// The stream is XML, which the meshes and actors are read from.
    pub xml: bool,
    /// The stream is NXU's binary form, which they are read from; neither set means the records alone.
    pub binary: bool,
    pub meshes: Vec<TriangleMesh>,
    pub actors: Vec<Actor>,
    pub actor_records: Vec<ActorRecord>,
    pub shape_records: Vec<ShapeRecord>,
}

/// One shape of a placeable's model (`.phy`).
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// `MMHShapeName`.
    pub name: String,
    /// The `MMHName` of the nearest node above it: `"GOB"`, or a door's mesh node.
    pub node: String,
    pub kind: Kind,
    /// `MMHShapeBoxDim`, a box's half extents.
    pub dimensions: Point,
    /// `MMHShapeRadius`.
    pub radius: f32,
    /// `MMHShapeHeight`.
    pub height: f32,
    /// `MMHShapeRotation`: `x, y, z, w`.
    pub rotation: [f32; 4],
    /// `MMHShapePosition`.
    pub position: Point,
    /// `bits0`, built from the flags as the engine builds it.
    pub mask: u32,
    /// `MMHShapeFadeable`.
    pub fadeable: bool,
    /// Its `cobj`'s `MMHNodeCollisionObjType`: `1` or `2`.
    pub object_type: u32,
    /// `MMHShapeAllowEmitterSpawn`.
    pub allow_emitter_spawn: bool,
    /// `MMHShapeVolume` (cubic metres).
    pub volume: f32,
    /// Its node's place in the model, from [`shapes_of_with_model`]; identity without the model.
    pub frame: Pose,
    /// A mesh shape's points and triangles ([`Kind::Mesh`]), from its cooked stream ([`cooked_mesh_of`]).
    pub mesh: TriangleMesh,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            name: String::new(),
            node: String::new(),
            kind: Kind::Unknown,
            dimensions: [0.0; 3],
            radius: 0.0,
            height: 0.0,
            rotation: [0.0, 0.0, 0.0, 1.0],
            position: [0.0; 3],
            mask: 0,
            fadeable: false,
            object_type: 0,
            allow_emitter_spawn: false,
            volume: 0.0,
            frame: Pose::default(),
            mesh: TriangleMesh::default(),
        }
    }
}

/// One shape a swept capsule touched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeHit {
    pub hit: SweepHit,
    /// The shape's own mask; the engine's record holds the query's instead.
    pub bits0: u32,
    /// A level's actor index in [`StaticPhysics::actors`]; `-1` for a placeable's.
    pub actor: i32,
    /// A level's actor room; `-1` for a placeable's.
    pub room: i32,
    /// The shape's index in its actor's shapes, or in the placeable's.
    pub shape: i32,
}

impl Default for ShapeHit {
    fn default() -> Self {
        Self {
            hit: SweepHit::default(),
            bits0: 0,
            actor: -1,
            room: -1,
            shape: -1,
        }
    }
}

/// Which of a sweep's hits the camera keeps: the one whose point is nearest the sweep's start, or the farthest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Nearest,
    Farthest,
}
