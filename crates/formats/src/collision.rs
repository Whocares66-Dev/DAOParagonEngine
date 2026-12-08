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

use std::collections::BTreeMap;

use crate::bytes;
use crate::gff4::{self, Type};
use crate::model;
use crate::tags;

// GFF4 field labels in `.phy` files.
const MMH_NAME: u32 = 6000;
const OBJ_TYPE: u32 = 6057;
const SHAPE_TYPE: u32 = 6058;
const SHAPE_ROTATION: u32 = 6060;
const SHAPE_POSITION: u32 = 6061;
const MASK_ALL: u32 = 6063;
const MASK_ITEMS: u32 = 6065;
const MASK_CREATURES: u32 = 6066;
const MASK_PLACEABLES: u32 = 6067;
const MASK_TRIGGERS: u32 = 6068;
const MASK_STATIC_GEOMETRY: u32 = 6069;
const MASK_NONWALKABLE: u32 = 6070;
const BOX_DIM: u32 = 6071;
const RADIUS: u32 = 6072;
const HEIGHT: u32 = 6073;
const COOKED_STREAM: u32 = 6077;
const SHAPE_VOLUME: u32 = 6240;
const SHAPE_NAME: u32 = 6241;
const ALLOW_EMITTER_SPAWN: u32 = 6244;
const FADEABLE: u32 = 6252;
const MASK_WATER: u32 = 6277;
const MASK_TERRAIN_WALL: u32 = 6295;
const MASK_WALKABLE: u32 = 6305;
const TYPE_STRUCT: u32 = 6998;
const CHILDREN: u32 = 6999;

const ACTOR_RECORD_SIZE: usize = 16;
const SHAPE_RECORD_SIZE: usize = 12;
const MAX_PHY_DEPTH: usize = 64;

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

// --- XML parsing for `.opf` ---

fn trimmed(text: &str) -> &str {
    let b = text.as_bytes();
    let mut start = 0;
    let mut end = b.len();
    while start < end && tags::space(b[start]) {
        start += 1;
    }
    while end > start && tags::space(b[end - 1]) {
        end -= 1;
    }
    &text[start..end]
}

fn trimmed_bytes(mut bytes: &[u8]) -> &[u8] {
    while let Some(&first) = bytes.first() {
        if tags::space(first) {
            bytes = &bytes[1..];
        } else {
            break;
        }
    }
    while let Some(&last) = bytes.last() {
        if tags::space(last) {
            bytes = &bytes[..bytes.len() - 1];
        } else {
            break;
        }
    }
    bytes
}

fn for_each_word(text: &str, mut take: impl FnMut(&str)) {
    let b = text.as_bytes();
    let mut at = 0;
    while at < b.len() {
        while at < b.len() && tags::space(b[at]) {
            at += 1;
        }
        let mut end = at;
        while end < b.len() && !tags::space(b[end]) {
            end += 1;
        }
        if end > at {
            take(&text[at..end]);
        }
        at = end;
    }
}

fn parse_f32(word: &str) -> Option<f32> {
    tags::from_chars(word)
        .filter(|&(_, len)| len == word.len())
        .map(|(v, _)| v)
}

fn parse_u32(word: &str) -> Option<u32> {
    if word.starts_with('+') {
        return None;
    }
    word.parse::<u32>().ok()
}

fn parse_i32(word: &str) -> Option<i32> {
    if word.starts_with('+') {
        return None;
    }
    word.parse::<i32>().ok()
}

fn floats_of(text: &str) -> Vec<f32> {
    let mut out = Vec::new();
    for_each_word(text, |word| {
        if let Some(v) = parse_f32(word) {
            out.push(v);
        }
    });
    out
}

fn u32s_of(text: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for_each_word(text, |word| {
        if let Some(v) = parse_u32(word) {
            out.push(v);
        }
    });
    out
}

fn i32s_of(text: &str) -> Vec<i32> {
    let mut out = Vec::new();
    for_each_word(text, |word| {
        if let Some(v) = parse_i32(word) {
            out.push(v);
        }
    });
    out
}

fn attribute_f32(tag: &str, name: &str, otherwise: f32) -> f32 {
    tags::attribute(tag, name)
        .as_deref()
        .and_then(parse_f32)
        .unwrap_or(otherwise)
}

fn attribute_u32(tag: &str, name: &str, otherwise: u32) -> u32 {
    tags::attribute(tag, name)
        .as_deref()
        .and_then(parse_u32)
        .unwrap_or(otherwise)
}

/// An actor's `userProperties`, `"a,b,c"`: its record's index, then each of its shapes'.
fn record_indices(text: &str) -> Vec<i32> {
    let replaced = text.replace(',', " ");
    i32s_of(&replaced)
}

/// A pose's twelve numbers: the turn's rows, then the translation. Fewer leave it as it was.
fn read_pose(text: &str, pose: &mut Pose) {
    let numbers = floats_of(text);
    if numbers.len() < 12 {
        return;
    }
    pose.rotation.copy_from_slice(&numbers[..9]);
    pose.translation = [numbers[9], numbers[10], numbers[11]];
}

fn kind_of(element: &str) -> Kind {
    match element {
        "NxBoxShapeDesc" => Kind::Box,
        "NxCapsuleShapeDesc" => Kind::Capsule,
        "NxSphereShapeDesc" => Kind::Sphere,
        "NxTriangleMeshShapeDesc" => Kind::Mesh,
        "NxConvexShapeDesc" => Kind::Convex,
        _ => Kind::Unknown,
    }
}

/// A shape's element, `NxBoxShapeDesc` and kin, as against `NxShapeDesc` within it.
fn is_shape_element(element: &str) -> bool {
    element != "NxShapeDesc" && element.starts_with("Nx") && element.ends_with("ShapeDesc")
}

struct XmlReader<'a> {
    text: &'a str,
    out: &'a mut StaticPhysics,
    open: Vec<&'a str>,
    mesh_ids: BTreeMap<String, i32>,
    records: Vec<Vec<i32>>,
    actor: Option<usize>,
    shape: Option<usize>,
}

impl<'a> XmlReader<'a> {
    fn new(text: &'a str, out: &'a mut StaticPhysics) -> Self {
        Self {
            text,
            out,
            open: Vec::new(),
            mesh_ids: BTreeMap::new(),
            records: Vec::new(),
            actor: None,
            shape: None,
        }
    }

    fn run(&mut self) {
        for tag in tags::tags(self.text) {
            self.take(tag);
        }
    }

    fn text_after(&self, tag: &'a str) -> &'a str {
        let tag_offset = tag.as_ptr() as usize - self.text.as_ptr() as usize;
        let from = tag_offset + tag.len() + 1;
        if from >= self.text.len() {
            return "";
        }
        let rest = &self.text[from..];
        let to = rest.find('<').unwrap_or(rest.len());
        trimmed(&rest[..to])
    }

    fn parent(&self) -> &'a str {
        self.open.last().copied().unwrap_or("")
    }

    fn take(&mut self, tag: &'a str) {
        if tag.starts_with('/') {
            if let Some(popped) = self.open.pop() {
                if popped == "NxActorDesc" {
                    self.actor = None;
                } else if is_shape_element(popped) {
                    self.shape = None;
                }
            }
            return;
        }
        let element = tags::element_of(tag);
        self.open_element(element, tag);
        if !tag.ends_with('/') {
            self.open.push(element);
        }
    }

    fn open_element(&mut self, element: &'a str, tag: &'a str) {
        let parent = self.parent();
        if element == "NxTriangleMeshDesc" {
            let id = tags::attribute(tag, "id").unwrap_or_default();
            self.mesh_ids.insert(id.clone(), self.out.meshes.len() as i32);
            self.out.meshes.push(TriangleMesh {
                id,
                points: Vec::new(),
                triangles: Vec::new(),
            });
        } else if parent == "NxSimpleTriangleMesh" && !self.out.meshes.is_empty() {
            self.mesh(element, tag);
        } else if element == "NxActorDesc" {
            self.open_actor(tag);
        } else if self.actor.is_some() && parent == "NxActorDesc" {
            self.actor_child(element, tag);
        } else if self.shape.is_some() && parent == "NxShapeDesc" {
            self.shape_child(element, tag);
        } else if let (Some(a), Some(s)) = (self.actor, self.shape)
            && element == "NxShapeDesc"
        {
            self.out.actors[a].shapes[s].name = tags::attribute(tag, "name").unwrap_or_default();
        }
    }

    fn mesh(&mut self, element: &str, tag: &'a str) {
        let text = self.text_after(tag);
        let mesh = self.out.meshes.last_mut().expect("non-empty meshes");
        if element == "points" {
            let numbers = floats_of(text);
            for &chunk in numbers.as_chunks::<3>().0 {
                mesh.points.push(chunk);
            }
        } else if element == "triangles" {
            let numbers = u32s_of(text);
            for &chunk in numbers.as_chunks::<3>().0 {
                mesh.triangles.push(chunk);
            }
        }
    }

    fn open_actor(&mut self, tag: &str) {
        let actor = Actor {
            id: tags::attribute(tag, "id").unwrap_or_default(),
            name: tags::attribute(tag, "name").unwrap_or_default(),
            has_body: tags::attribute(tag, "hasBody").as_deref() == Some("true"),
            ..Actor::default()
        };
        self.records.push(record_indices(
            &tags::attribute(tag, "userProperties").unwrap_or_default(),
        ));
        self.out.actors.push(actor);
        self.actor = Some(self.out.actors.len() - 1);
        self.shape = None;
    }

    fn actor_child(&mut self, element: &str, tag: &'a str) {
        let a = self.actor.expect("active actor");
        if element == "globalPose" {
            let text = self.text_after(tag);
            read_pose(text, &mut self.out.actors[a].global_pose);
        } else if element == "group" {
            let text = self.text_after(tag);
            self.out.actors[a].group = parse_u32(text).unwrap_or(0);
        } else if is_shape_element(element) {
            let mut shape = StaticShape {
                kind: kind_of(element),
                radius: attribute_f32(tag, "radius", 0.0),
                height: attribute_f32(tag, "height", 0.0),
                ..StaticShape::default()
            };
            if let Some(dimensions) = tags::attribute(tag, "dimensions") {
                let numbers = floats_of(&dimensions);
                if numbers.len() == 3 {
                    shape.dimensions = [numbers[0], numbers[1], numbers[2]];
                }
            }
            if let Some(mesh) = tags::attribute(tag, "meshData") {
                shape.mesh = self.mesh_ids.get(&mesh).copied().unwrap_or(-1);
            }
            self.out.actors[a].shapes.push(shape);
            self.shape = Some(self.out.actors[a].shapes.len() - 1);
        }
    }

    fn shape_child(&mut self, element: &str, tag: &'a str) {
        let a = self.actor.expect("active actor");
        let s = self.shape.expect("active shape");
        if element == "localPose" {
            let text = self.text_after(tag);
            read_pose(text, &mut self.out.actors[a].shapes[s].local_pose);
        } else if element == "group" {
            let text = self.text_after(tag);
            self.out.actors[a].shapes[s].group = parse_u32(text).unwrap_or(0);
        } else if element == "NxGroupsMask" {
            self.out.actors[a].shapes[s].groups_mask = [
                attribute_u32(tag, "bits0", 0),
                attribute_u32(tag, "bits1", 0),
                attribute_u32(tag, "bits2", 0),
                attribute_u32(tag, "bits3", 0),
            ];
        }
    }
}

/// Gives each actor and shape its record's index from its `userProperties`, and each actor its record's room, as
/// `NXU_notifyActor` (`0x0082A6F0`) points their `userData` at the records.
fn link(physics: &mut StaticPhysics, records: &[Vec<i32>]) {
    for (actor, indices) in physics.actors.iter_mut().zip(records.iter()) {
        let Some(&actor_rec) = indices.first() else {
            continue;
        };
        actor.record = actor_rec;
        if let Ok(idx) = usize::try_from(actor_rec)
            && let Some(rec) = physics.actor_records.get(idx)
        {
            actor.room = rec.room;
        }
        for (shape, &rec_idx) in actor.shapes.iter_mut().zip(indices.iter().skip(1)) {
            shape.record = rec_idx;
        }
    }
}

// --- Binary NXU stream (`.arl` `EnvStatPhysData`) ---

const BLOCK_MAGIC: u32 = 0x00AB_CDEF;
const BLOCK_END: u32 = 0x0123_4567;
const BLOCK_HEAD: usize = 16;
const STREAM_HEAD: usize = 19;
const MAX_BINARY_DEPTH: usize = 8;
/// `NX_MF_16_BIT_INDICES`.
const MESH_FLAG_16_BIT: u32 = 2;

#[derive(Clone, Copy, Debug)]
struct BlockTypes {
    sdk: u32,
    shape_desc: u32,
    box_shape: u32,
    sphere: u32,
    capsule: u32,
    mesh: u32,
    actor: u32,
    simple_mesh: u32,
    mesh_desc: u32,
    groups_mask: u32,
}

/// SDK 272 (`0x110`) is the 132 levels with an `.opf`; 281 (`0x119`) is 18 of the 26 core levels without one.
const BLOCK_TYPES: [BlockTypes; 2] = [
    BlockTypes {
        sdk: 272,
        shape_desc: 31,
        box_shape: 32,
        sphere: 34,
        capsule: 35,
        mesh: 38,
        actor: 41,
        simple_mesh: 7,
        mesh_desc: 9,
        groups_mask: 17,
    },
    BlockTypes {
        sdk: 281,
        shape_desc: 32,
        box_shape: 33,
        sphere: 35,
        capsule: 36,
        mesh: 39,
        actor: 42,
        simple_mesh: 7,
        mesh_desc: 9,
        groups_mask: 17,
    },
];

#[derive(Clone, Copy, Debug)]
struct Block {
    kind: u32,
    body: usize,
    end: usize,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
    failed: bool,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8], at: usize, end: usize) -> Self {
        Self {
            bytes: &bytes[..end],
            at,
            failed: false,
        }
    }

    fn take_u16(&mut self) -> u16 {
        if let Ok(v) = bytes::u16_at(self.bytes, self.at, "NXU u16") {
            self.at += 2;
            v
        } else {
            self.failed = true;
            0
        }
    }

    fn take_u32(&mut self) -> u32 {
        if let Ok(v) = bytes::u32_at(self.bytes, self.at, "NXU u32") {
            self.at += 4;
            v
        } else {
            self.failed = true;
            0
        }
    }

    fn take_f32(&mut self) -> f32 {
        if let Ok(v) = bytes::f32_at(self.bytes, self.at, "NXU f32") {
            self.at += 4;
            v
        } else {
            self.failed = true;
            0.0
        }
    }

    fn skip(&mut self, count: usize) {
        let remaining = self.bytes.len() - self.at.min(self.bytes.len());
        if count > remaining {
            self.failed = true;
            return;
        }
        self.at += count;
    }

    fn string(&mut self) -> String {
        let length = self.take_u32() as usize;
        if self.failed || length == 0 {
            return String::new();
        }
        let from = self.at;
        let Some(total) = length.checked_add(1) else {
            self.failed = true;
            return String::new();
        };
        self.skip(total);
        if self.failed {
            String::new()
        } else {
            String::from_utf8_lossy(&self.bytes[from..from + length]).into_owned()
        }
    }

    /// A pose as the binary stream has it: the turn's three rows, each followed by its translation's number.
    fn pose(&mut self) -> Pose {
        let mut pose = Pose::default();
        for row in 0..3 {
            for column in 0..3 {
                pose.rotation[row * 3 + column] = self.take_f32();
            }
            pose.translation[row] = self.take_f32();
        }
        pose
    }
}

struct BinaryReader<'a> {
    stream: &'a [u8],
    out: &'a mut StaticPhysics,
    types: BlockTypes,
    failed: bool,
    mesh_ids: BTreeMap<String, i32>,
    records: Vec<Vec<i32>>,
}

impl<'a> BinaryReader<'a> {
    fn new(stream: &'a [u8], out: &'a mut StaticPhysics) -> Self {
        Self {
            stream,
            out,
            types: BLOCK_TYPES[0],
            failed: false,
            mesh_ids: BTreeMap::new(),
            records: Vec::new(),
        }
    }

    fn run(&mut self) -> bool {
        if self.stream.len() < STREAM_HEAD || !self.stream.starts_with(b"NXUSTREAM") {
            return false;
        }
        let sdk = bytes::u32_at(self.stream, 11, "NXU sdk").unwrap_or(0);
        let Some(&found) = BLOCK_TYPES.iter().find(|t| t.sdk == sdk) else {
            return false;
        };
        self.types = found;
        let top = self.children(STREAM_HEAD, self.stream.len());
        for &block in &top {
            self.visit(block, 0);
        }
        !top.is_empty() && !self.failed
    }

    fn is_head(&self, at: usize) -> bool {
        bytes::u32_at(self.stream, at, "NXU head magic").ok() == Some(BLOCK_MAGIC)
            && bytes::u32_at(self.stream, at + 12, "NXU head end").ok() == Some(BLOCK_END)
    }

    fn children(&mut self, from: usize, end: usize) -> Vec<Block> {
        let mut blocks = Vec::new();
        let mut at = from;
        while at + BLOCK_HEAD <= end {
            let search_end = end - BLOCK_HEAD + 1;
            let Some(rel) = self.stream[at..search_end].iter().position(|&b| b == 0xEF) else {
                break;
            };
            at += rel;
            if !self.is_head(at) {
                at += 1;
                continue;
            }
            let length = bytes::u32_at(self.stream, at + 8, "NXU block length").unwrap_or(0) as usize;
            if length < BLOCK_HEAD || length > end - at {
                self.failed = true;
                return blocks;
            }
            let kind = bytes::u32_at(self.stream, at + 4, "NXU block type").unwrap_or(0);
            blocks.push(Block {
                kind,
                body: at + BLOCK_HEAD,
                end: at + length,
            });
            at += length;
        }
        blocks
    }

    fn visit(&mut self, block: Block, depth: usize) {
        if block.kind == self.types.mesh_desc {
            self.read_mesh(block);
        } else if block.kind == self.types.actor {
            self.read_actor(block);
        } else if depth < MAX_BINARY_DEPTH {
            for child in self.children(block.body, block.end) {
                self.visit(child, depth + 1);
            }
        }
    }

    fn read_mesh(&mut self, block: Block) {
        let mut head = Cursor::new(self.stream, block.body, block.end);
        let id = head.string();
        self.failed |= head.failed;
        let mesh_index = self.out.meshes.len();
        self.mesh_ids.insert(id.clone(), mesh_index as i32);
        self.out.meshes.push(TriangleMesh {
            id,
            points: Vec::new(),
            triangles: Vec::new(),
        });
        for child in self.children(block.body, block.end) {
            if child.kind == self.types.simple_mesh {
                let ok = self.read_points_and_triangles(child, mesh_index);
                self.failed |= !ok;
            }
        }
    }

    fn read_points_and_triangles(&mut self, block: Block, mesh_index: usize) -> bool {
        let mut c = Cursor::new(self.stream, block.body, block.end);
        let size = block.end - block.body;
        let point_count = c.take_u32() as usize;
        if c.failed || size < 12 || point_count > (size - 12) / 12 {
            return false;
        }
        let mesh = &mut self.out.meshes[mesh_index];
        for _ in 0..point_count {
            let p = [c.take_f32(), c.take_f32(), c.take_f32()];
            mesh.points.push(p);
        }
        let triangle_count = c.take_u32() as usize;
        let flags = bytes::u32_at(self.stream, block.end - 4, "NXU mesh flags").unwrap_or(0);
        let width: usize = if flags & MESH_FLAG_16_BIT != 0 { 2 } else { 4 };
        let expected = point_count
            .checked_mul(12)
            .and_then(|p| triangle_count.checked_mul(3 * width).and_then(|t| p.checked_add(t)))
            .and_then(|sum| sum.checked_add(12));
        if c.failed || expected != Some(size) {
            return false;
        }
        for _ in 0..triangle_count {
            let mut tri = [0u32; 3];
            for idx in &mut tri {
                *idx = if width == 2 {
                    u32::from(c.take_u16())
                } else {
                    c.take_u32()
                };
            }
            mesh.triangles.push(tri);
        }
        !c.failed
    }

    fn read_actor(&mut self, block: Block) {
        let mut c = Cursor::new(self.stream, block.body, block.end);
        let mut actor = Actor {
            id: c.string(),
            ..Actor::default()
        };
        let user_props = c.string();
        self.records.push(record_indices(&user_props));
        actor.has_body = c.take_u32() != 0;
        actor.name = c.string();
        actor.global_pose = c.pose();
        // A quaternion (0, 0, 0, 1) in every actor, the density, the flags.
        c.skip(16 + 4 + 4);
        actor.group = c.take_u32();
        self.failed |= c.failed;
        for child in self.children(block.body, block.end) {
            if let Some(kind) = self.kind_of_block(child.kind) {
                let shape = self.read_shape(child, kind);
                actor.shapes.push(shape);
            } else {
                self.failed = true;
            }
        }
        self.out.actors.push(actor);
    }

    fn kind_of_block(&self, kind: u32) -> Option<Kind> {
        if kind == self.types.box_shape {
            Some(Kind::Box)
        } else if kind == self.types.sphere {
            Some(Kind::Sphere)
        } else if kind == self.types.capsule {
            Some(Kind::Capsule)
        } else if kind == self.types.mesh {
            Some(Kind::Mesh)
        } else {
            None
        }
    }

    fn read_shape(&mut self, block: Block, kind: Kind) -> StaticShape {
        let mut shape = StaticShape {
            kind,
            ..StaticShape::default()
        };
        let mut c = Cursor::new(self.stream, block.body, block.end);
        match kind {
            Kind::Box => {
                shape.dimensions = [c.take_f32(), c.take_f32(), c.take_f32()];
            }
            Kind::Sphere => {
                shape.radius = c.take_f32();
            }
            Kind::Capsule => {
                shape.radius = c.take_f32();
                shape.height = c.take_f32();
            }
            _ => {
                let mesh_name = c.string();
                shape.mesh = self.mesh_ids.get(&mesh_name).copied().unwrap_or(-1);
            }
        }
        self.failed |= c.failed;
        for child in self.children(block.body, block.end) {
            if child.kind == self.types.shape_desc {
                self.read_shape_desc(child, &mut shape);
            }
        }
        shape
    }

    fn read_shape_desc(&mut self, block: Block, shape: &mut StaticShape) {
        let mut c = Cursor::new(self.stream, block.body, block.end);
        let _user_props = c.string();
        shape.name = c.string();
        shape.local_pose = c.pose();
        // A quaternion (0, 0, 0, 1) in every shape, the shape flags.
        c.skip(16 + 4);
        shape.group = c.take_u32();
        self.failed |= c.failed;
        for child in self.children(block.body, block.end) {
            if child.kind == self.types.groups_mask {
                let mut mask = Cursor::new(self.stream, child.body, child.end);
                for bits in &mut shape.groups_mask {
                    *bits = mask.take_u32();
                }
                self.failed |= mask.failed;
            }
        }
    }
}

fn read_binary(stream: &[u8], out: &mut StaticPhysics) {
    let mut read = StaticPhysics::default();
    let mut reader = BinaryReader::new(stream, &mut read);
    if !reader.run() {
        return;
    }
    let records = std::mem::take(&mut reader.records);
    out.meshes = read.meshes;
    out.actors = read.actors;
    out.binary = true;
    link(out, &records);
}

fn read_records(bytes: &[u8], mut at: usize, out: &mut StaticPhysics) -> bool {
    let Ok(actors) = bytes::u32_at(bytes, at, "actor record count") else {
        return false;
    };
    let actors = actors as usize;
    if actors > (bytes.len() - at - 4) / ACTOR_RECORD_SIZE {
        return false;
    }
    at += 4;
    for _ in 0..actors {
        out.actor_records.push(ActorRecord {
            first: bytes::i32_at(bytes, at, "actor record first").unwrap_or(-1),
            second: bytes::i32_at(bytes, at + 4, "actor record second").unwrap_or(0),
            room: bytes::i32_at(bytes, at + 8, "actor record room").unwrap_or(-1),
            sound: bytes::i32_at(bytes, at + 12, "actor record sound").unwrap_or(0),
        });
        at += ACTOR_RECORD_SIZE;
    }
    let Ok(shapes) = bytes::u32_at(bytes, at, "shape record count") else {
        return false;
    };
    let shapes = shapes as usize;
    if shapes > (bytes.len() - at - 4) / SHAPE_RECORD_SIZE {
        return false;
    }
    at += 4;
    for _ in 0..shapes {
        out.shape_records.push(ShapeRecord {
            words: [
                bytes::u32_at(bytes, at, "shape record 0").unwrap_or(0),
                bytes::u32_at(bytes, at + 4, "shape record 1").unwrap_or(0),
                bytes::u32_at(bytes, at + 8, "shape record 2").unwrap_or(0),
            ],
        });
        at += SHAPE_RECORD_SIZE;
    }
    at == bytes.len()
}

/// Returns a level's static physics from an `.opf`'s bytes or `EnvStatPhysData`'s; `None` if they are not so framed.
/// A binary stream of a version without known block numbers, or that is damaged, gives the records alone.
pub fn static_physics_of(bytes: &[u8]) -> Option<StaticPhysics> {
    let total = bytes::u32_at(bytes, 0, "opf total length").ok()? as usize;
    let length = bytes::u32_at(bytes, 4, "opf stream length").ok()? as usize;
    if total != bytes.len() || length > bytes.len() - 8 {
        return None;
    }
    let mut out = StaticPhysics::default();
    if !read_records(bytes, 8 + length, &mut out) {
        return None;
    }
    let stream_bytes = &bytes[8..8 + length];
    out.xml = trimmed_bytes(stream_bytes).starts_with(b"<NXUSTREAM2>");
    if out.xml {
        let text = String::from_utf8_lossy(stream_bytes);
        let mut reader = XmlReader::new(&text, &mut out);
        reader.run();
        let records = std::mem::take(&mut reader.records);
        link(&mut out, &records);
    } else {
        read_binary(stream_bytes, &mut out);
    }
    Some(out)
}

// --- Cooked mesh & `.phy` shapes ---

/// Returns a triangle mesh from PhysX's cooked form, the `MMHShapeCookedDataStream` of a `.phy`'s mesh shape: its
/// points and its triangles' indices.
///
/// Returns `None` for bytes that are not a cooked mesh of version 1, or that run out.
pub fn cooked_mesh_of(stream: &[u8]) -> Option<TriangleMesh> {
    const MAGIC: &[u8; 8] = b"NXS\x01MESH";
    const BYTE_INDICES: u32 = 0x8;
    const SHORT_INDICES: u32 = 0x10;
    // After the magic (8), version (4), flags (4), convex edge threshold (4), height field axis (4) and extent (4).
    const COUNTS_AT: usize = 28;
    if stream.len() < COUNTS_AT + 8
        || &stream[..8] != MAGIC
        || bytes::u32_at(stream, 8, "cooked version").ok() != Some(1)
    {
        return None;
    }
    let flags = bytes::u32_at(stream, 12, "cooked flags").unwrap_or(0);
    let points = bytes::u32_at(stream, COUNTS_AT, "cooked points").unwrap_or(0) as usize;
    let triangles = bytes::u32_at(stream, COUNTS_AT + 4, "cooked triangles").unwrap_or(0) as usize;
    let width: usize = if flags & BYTE_INDICES != 0 {
        1
    } else if flags & SHORT_INDICES != 0 {
        2
    } else {
        4
    };
    let points_at = COUNTS_AT + 8;
    if (stream.len() - points_at) / 12 < points {
        return None;
    }
    let indices_at = points_at + points * 12;
    if (stream.len() - indices_at) / (3 * width) < triangles {
        return None;
    }
    let mut mesh = TriangleMesh {
        id: String::new(),
        points: Vec::with_capacity(points),
        triangles: Vec::with_capacity(triangles),
    };
    for i in 0..points {
        let at = points_at + i * 12;
        mesh.points.push([
            bytes::f32_at(stream, at, "cooked x").unwrap_or(0.0),
            bytes::f32_at(stream, at + 4, "cooked y").unwrap_or(0.0),
            bytes::f32_at(stream, at + 8, "cooked z").unwrap_or(0.0),
        ]);
    }
    let index = |n: usize| -> u32 {
        let at = indices_at + n * width;
        match width {
            1 => u32::from(stream[at]),
            2 => u32::from(bytes::u16_at(stream, at, "cooked idx16").unwrap_or(0)),
            _ => bytes::u32_at(stream, at, "cooked idx32").unwrap_or(0),
        }
    };
    for t in 0..triangles {
        mesh.triangles.push([index(3 * t), index(3 * t + 1), index(3 * t + 2)]);
    }
    Some(mesh)
}

/// Returns the mask the engine builds from a `.phy` shape's `MMHShapeCollisionMask*` flags (`0x00589DB0`).
pub fn mask_of_struct(shap: &gff4::Struct<'_>) -> u32 {
    const FLAGS: [(u32, u32); 9] = [
        (MASK_ITEMS, ITEMS),
        (MASK_CREATURES, CREATURES),
        (MASK_PLACEABLES, PLACEABLES),
        (MASK_TRIGGERS, TRIGGERS),
        (MASK_STATIC_GEOMETRY, STATIC_GEOMETRY),
        (MASK_NONWALKABLE, NONWALKABLE),
        (MASK_WALKABLE, WALKABLE),
        (MASK_WATER, WATER),
        (MASK_TERRAIN_WALL, TERRAIN_WALL),
    ];
    let flag = |label: u32| shap.u8(label).unwrap_or(0) != 0;
    let mut mask = if flag(MASK_ALL) { ALL } else { 0 };
    for (label, bit) in FLAGS {
        if flag(label) {
            mask |= bit;
        }
    }
    if mask != 0 {
        mask |= ANY;
    }
    if !flag(FADEABLE) && (mask & STATIC_GEOMETRY) != 0 {
        mask |= NOT_FADEABLE;
    }
    mask
}

/// Returns the OR of shapes' masks: what the engine keeps at a placeable's `+0x6D8`.
pub fn mask_of(shapes: &[Shape]) -> u32 {
    shapes.iter().fold(0u32, |acc, s| acc | s.mask)
}

fn point_of_floats(floats: Option<gff4::Floats>) -> Point {
    match floats {
        Some(f) if f.len() >= 3 => [f[0], f[1], f[2]],
        _ => [0.0; 3],
    }
}

fn shape_of(shap: &gff4::Struct<'_>, node: &str, object_type: u32) -> Shape {
    let mut shape = Shape {
        name: shap.string(SHAPE_NAME).unwrap_or_default(),
        node: node.to_owned(),
        kind: Kind::from_u32(shap.u32(SHAPE_TYPE).unwrap_or(0)),
        position: point_of_floats(shap.floats(SHAPE_POSITION)),
        mask: mask_of_struct(shap),
        fadeable: shap.u8(FADEABLE).unwrap_or(0) != 0,
        object_type,
        allow_emitter_spawn: shap.u8(ALLOW_EMITTER_SPAWN).unwrap_or(0) != 0,
        volume: shap.f32(SHAPE_VOLUME).unwrap_or(0.0),
        ..Shape::default()
    };
    if let Some(rot) = shap.floats(SHAPE_ROTATION)
        && rot.len() == 4
    {
        shape.rotation = [rot[0], rot[1], rot[2], rot[3]];
    }
    if let Some(size) = shap.child(TYPE_STRUCT) {
        shape.dimensions = point_of_floats(size.floats(BOX_DIM));
        shape.radius = size.f32(RADIUS).unwrap_or(0.0);
        shape.height = size.f32(HEIGHT).unwrap_or(0.0);
        if shape.kind == Kind::Mesh
            && let Some(raw) = size.list_bytes(COOKED_STREAM, Type::U8)
        {
            shape.mesh = cooked_mesh_of(raw).unwrap_or_default();
        }
    }
    shape
}

fn walk_phy(node: &gff4::Struct<'_>, name: &str, object_type: u32, depth: usize, out: &mut Vec<Shape>) {
    if depth >= MAX_PHY_DEPTH {
        return;
    }
    for child in node.structs(CHILDREN) {
        let label = child.label();
        if label == "shap" {
            out.push(shape_of(&child, name, object_type));
            continue;
        }
        let own = child.string(MMH_NAME);
        let next_name = own.as_deref().unwrap_or(name);
        let next_type = if label == "cobj" {
            child.u32(OBJ_TYPE).unwrap_or(0)
        } else {
            object_type
        };
        walk_phy(&child, next_name, next_type, depth + 1, out);
    }
}

/// Returns a placeable model's shapes, in the file's order; empty for a file that is no `.phy`.
pub fn shapes_of(phy: &gff4::File<'_>) -> Vec<Shape> {
    let mut out = Vec::new();
    let Some(root) = phy.root() else {
        return out;
    };
    if phy.file_type() != "PHY" {
        return out;
    }
    let root_name = root.string(MMH_NAME).unwrap_or_default();
    walk_phy(&root, &root_name, 0, 0, &mut out);
    out
}

/// Returns a placeable model's shapes, each in its node's place in the model ([`Shape::frame`]): a door's leaf where
/// the `.mmh`'s node puts it. A shape under a node the model lacks keeps its identity frame.
pub fn shapes_of_with_model(phy: &gff4::File<'_>, model: &model::Hierarchy) -> Vec<Shape> {
    let mut shapes = shapes_of(phy);
    for shape in &mut shapes {
        let Some(found_idx) = model.nodes.iter().position(|n| n.name == shape.node) else {
            continue;
        };
        let mut chain = Vec::new();
        let mut cur = Some(found_idx);
        while let Some(at) = cur {
            if at >= model.nodes.len() || chain.len() > model.nodes.len() {
                break;
            }
            chain.push(&model.nodes[at]);
            cur = model.nodes[at].parent;
        }
        let mut frame = Pose::default();
        for node in chain.into_iter().rev() {
            frame = compose(frame, pose_of(node.rotation, node.translation));
        }
        shape.frame = frame;
    }
    shapes
}

/// Returns a shape's pose in its model, as the engine hands it to PhysX: its node's frame, then its own pose, and for
/// a capsule its inner pose, which stands it up along its own `z` on its position.
pub fn local_pose_of(shape: &Shape) -> Pose {
    let mut own = pose_of(shape.rotation, shape.position);
    if shape.kind == Kind::Capsule {
        const HALF_ROOT_2: f32 = std::f32::consts::FRAC_1_SQRT_2;
        own = compose(
            own,
            pose_of(
                [-HALF_ROOT_2, 0.0, 0.0, HALF_ROOT_2],
                [0.0, 0.0, shape.radius + (shape.height / 2.0)],
            ),
        );
    }
    compose(shape.frame, own)
}

// --- Capsule / sphere helpers ---

/// Returns a creature's capsule stood at a place, as the engine makes it for its overlap query (`0x006B1600`).
pub fn creature_capsule(feet: Point, radius: f32, height: f32, centre_above: f32) -> Capsule {
    let centre = feet[2] + centre_above;
    Capsule {
        p0: [feet[0], feet[1], centre - (height * 0.5)],
        p1: [feet[0], feet[1], centre + (height * 0.5)],
        radius,
    }
}

/// Returns a sphere as the overlap and sweep functions take it: a capsule of no length.
pub const fn sphere_at(centre: Point, radius: f32) -> Capsule {
    Capsule {
        p0: centre,
        p1: centre,
        radius,
    }
}

/// Returns the shape the engine sweeps in the camera's queries: a capsule from `from` to `0.1 m` above it.
pub fn swept_capsule(from: Point, radius: f32) -> Capsule {
    Capsule {
        p0: from,
        p1: [from[0], from[1], from[2] + 0.1],
        radius,
    }
}

// --- Geometry primitives (from DAOLib's `RayCast.cpp`) ---

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn plus(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn times(a: Point, s: f32) -> Point {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: Point, b: Point) -> f32 {
    (a[0] * b[0]) + (a[1] * b[1]) + (a[2] * b[2])
}

fn cross(a: Point, b: Point) -> Point {
    [
        (a[1] * b[2]) - (a[2] * b[1]),
        (a[2] * b[0]) - (a[0] * b[2]),
        (a[0] * b[1]) - (a[1] * b[0]),
    ]
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn squared_distance(a: Point, b: Point) -> f32 {
    let d = minus(a, b);
    dot(d, d)
}

#[derive(Clone, Copy)]
struct Closest {
    squared: f32,
    on_shape: Point,
    on_segment: Point,
}

fn between(on_segment: Point, on_shape: Point) -> Closest {
    Closest {
        squared: squared_distance(on_segment, on_shape),
        on_shape,
        on_segment,
    }
}

fn nearer(one: Closest, other: Closest) -> Closest {
    if other.squared < one.squared { other } else { one }
}

fn ray_meets_triangle(t: Triangle, origin: Point, direction: Point, least: f32, most: f32) -> Option<f32> {
    let e1 = minus(t.b, t.a);
    let e2 = minus(t.c, t.a);
    let p = cross(direction, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let from = minus(origin, t.a);
    let u = dot(from, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(from, e1);
    let v = dot(direction, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let distance = dot(e2, q) * inv;
    if distance <= least || distance >= most {
        return None;
    }
    Some(distance)
}

fn segments_closest(p1: Point, q1: Point, p2: Point, q2: Point) -> Closest {
    const NONE: f32 = 1e-12;
    let d1 = minus(q1, p1);
    let d2 = minus(q2, p2);
    let r = minus(p1, p2);
    let a = dot(d1, d1);
    let e = dot(d2, d2);
    let f = dot(d2, r);
    let mut s = 0.0f32;
    let mut t = 0.0f32;
    if a <= NONE && e > NONE {
        t = clamp01(f / e);
    } else if a > NONE {
        let c = dot(d1, r);
        if e <= NONE {
            s = clamp01(-c / a);
        } else {
            let b = dot(d1, d2);
            let denominator = (a * e) - (b * b);
            s = if denominator > 0.0 {
                clamp01(((b * f) - (c * e)) / denominator)
            } else {
                0.0
            };
            t = ((b * s) + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = clamp01(-c / a);
            } else if t > 1.0 {
                t = 1.0;
                s = clamp01((b - c) / a);
            }
        }
    }
    between(plus(p1, times(d1, s)), plus(p2, times(d2, t)))
}

fn nearest_on_triangle(p: Point, t: Triangle) -> Point {
    let ab = minus(t.b, t.a);
    let ac = minus(t.c, t.a);
    let ap = minus(p, t.a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return t.a;
    }
    let bp = minus(p, t.b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return t.b;
    }
    let vc = (d1 * d4) - (d3 * d2);
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return plus(t.a, times(ab, d1 / (d1 - d3)));
    }
    let cp = minus(p, t.c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return t.c;
    }
    let vb = (d5 * d2) - (d1 * d6);
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return plus(t.a, times(ac, d2 / (d2 - d6)));
    }
    let va = (d3 * d6) - (d5 * d4);
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return plus(t.b, times(minus(t.c, t.b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denominator = 1.0 / (va + vb + vc);
    plus(t.a, plus(times(ab, vb * denominator), times(ac, vc * denominator)))
}

fn segment_enters_box(p0: Point, p1: Point, low: Point, high: Point) -> Option<f32> {
    let d = minus(p1, p0);
    let mut enter = 0.0f32;
    let mut leave = 1.0f32;
    for axis in 0..3 {
        if d[axis].abs() < 1e-12 {
            if p0[axis] < low[axis] || p0[axis] > high[axis] {
                return None;
            }
            continue;
        }
        let mut near = (low[axis] - p0[axis]) / d[axis];
        let mut far = (high[axis] - p0[axis]) / d[axis];
        if near > far {
            std::mem::swap(&mut near, &mut far);
        }
        enter = enter.max(near);
        leave = leave.min(far);
        if enter > leave {
            return None;
        }
    }
    Some(enter)
}

fn clamp_to_box(p: Point, low: Point, high: Point) -> Point {
    [
        p[0].clamp(low[0], high[0]),
        p[1].clamp(low[1], high[1]),
        p[2].clamp(low[2], high[2]),
    ]
}

fn segment_to_triangle(p0: Point, p1: Point, triangle: Triangle) -> Closest {
    let direction = minus(p1, p0);
    if let Some(distance) = ray_meets_triangle(triangle, p0, direction, 0.0, 1.0) {
        let at = plus(p0, times(direction, distance));
        return Closest {
            squared: 0.0,
            on_shape: at,
            on_segment: at,
        };
    }
    let mut best = between(p0, nearest_on_triangle(p0, triangle));
    best = nearer(best, between(p1, nearest_on_triangle(p1, triangle)));
    best = nearer(best, segments_closest(p0, p1, triangle.a, triangle.b));
    best = nearer(best, segments_closest(p0, p1, triangle.b, triangle.c));
    nearer(best, segments_closest(p0, p1, triangle.c, triangle.a))
}

fn segment_to_box(p0: Point, p1: Point, high: Point) -> Closest {
    let low = [-high[0], -high[1], -high[2]];
    if let Some(entry) = segment_enters_box(p0, p1, low, high) {
        let at = plus(p0, times(minus(p1, p0), entry));
        return Closest {
            squared: 0.0,
            on_shape: at,
            on_segment: at,
        };
    }
    let mut best = between(p0, clamp_to_box(p0, low, high));
    best = nearer(best, between(p1, clamp_to_box(p1, low, high)));
    let corner = |i: usize| -> Point {
        [
            if i & 1 != 0 { high[0] } else { low[0] },
            if i & 2 != 0 { high[1] } else { low[1] },
            if i & 4 != 0 { high[2] } else { low[2] },
        ]
    };
    for i in 0..8 {
        for bit in [1usize, 2, 4] {
            if i & bit == 0 {
                best = nearer(best, segments_closest(p0, p1, corner(i), corner(i | bit)));
            }
        }
    }
    best
}

fn overlaps_capsule_triangle(capsule: Capsule, triangle: Triangle) -> bool {
    segment_to_triangle(capsule.p0, capsule.p1, triangle).squared <= capsule.radius * capsule.radius
}

fn overlaps_capsule_capsule(capsule: Capsule, other: Capsule) -> bool {
    let reach = capsule.radius + other.radius;
    segments_closest(capsule.p0, capsule.p1, other.p0, other.p1).squared <= reach * reach
}

fn overlaps_capsule_box(capsule: Capsule, half_extents: Point) -> bool {
    segment_to_box(capsule.p0, capsule.p1, half_extents).squared <= capsule.radius * capsule.radius
}

/// Separating axis test of a triangle and an axis-aligned box (Akenine-Moller). Touching counts as meeting.
fn overlaps_triangle_box(triangle: Triangle, centre: Point, half_extents: Point) -> bool {
    if half_extents[0] < 0.0 || half_extents[1] < 0.0 || half_extents[2] < 0.0 {
        return false;
    }
    let v = [
        minus(triangle.a, centre),
        minus(triangle.b, centre),
        minus(triangle.c, centre),
    ];
    let parts = |axis: Point| -> bool {
        let p0 = dot(v[0], axis);
        let p1 = dot(v[1], axis);
        let p2 = dot(v[2], axis);
        let reach =
            (half_extents[0] * axis[0].abs()) + (half_extents[1] * axis[1].abs()) + (half_extents[2] * axis[2].abs());
        p0.min(p1).min(p2) > reach || p0.max(p1).max(p2) < -reach
    };
    let box_axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let edges = [minus(v[1], v[0]), minus(v[2], v[1]), minus(v[0], v[2])];
    if box_axes.iter().copied().any(parts) || parts(cross(edges[0], edges[1])) {
        return false;
    }
    for axis in box_axes {
        for edge in edges {
            if parts(cross(axis, edge)) {
                return false;
            }
        }
    }
    true
}

fn normal_against(motion: Point) -> Point {
    let length = dot(motion, motion).sqrt();
    if length < 1e-6 {
        return [0.0, 0.0, 1.0];
    }
    times(motion, -1.0 / length)
}

fn hit_at(t: f32, starts_inside: bool, closest: Closest, shape_radius: f32, motion: Point) -> SweepHit {
    let away = minus(closest.on_segment, closest.on_shape);
    let length = dot(away, away).sqrt();
    let normal = if length > 1e-6 {
        times(away, 1.0 / length)
    } else {
        normal_against(motion)
    };
    SweepHit {
        t,
        point: plus(closest.on_shape, times(normal, shape_radius)),
        normal,
        starts_inside,
    }
}

fn sweep_against(
    capsule: Capsule,
    motion: Point,
    shape_radius: f32,
    nearest: impl Fn(Point, Point) -> Closest,
) -> Option<SweepHit> {
    const SEARCH_STEPS: usize = 60;
    const GOLDEN: f32 = 0.618_034;

    let reach = capsule.radius + shape_radius;
    let most = reach * reach;
    let at = |t: f32| -> Closest {
        let step = times(motion, t);
        nearest(plus(capsule.p0, step), plus(capsule.p1, step))
    };
    let start = at(0.0);
    if start.squared <= most {
        return Some(hit_at(0.0, true, start, shape_radius, motion));
    }
    let mut low = 0.0f32;
    let mut high = 1.0f32;
    let mut x1 = high - (GOLDEN * (high - low));
    let mut x2 = low + (GOLDEN * (high - low));
    let mut f1 = at(x1).squared;
    let mut f2 = at(x2).squared;
    for _ in 0..SEARCH_STEPS {
        if f1 < f2 {
            high = x2;
            x2 = x1;
            f2 = f1;
            x1 = high - (GOLDEN * (high - low));
            f1 = at(x1).squared;
        } else {
            low = x1;
            x1 = x2;
            f1 = f2;
            x2 = low + (GOLDEN * (high - low));
            f2 = at(x2).squared;
        }
    }
    let mut t_least = (low + high) * 0.5;
    let mut least_squared = at(t_least).squared;
    let at_end = at(1.0).squared;
    if at_end <= least_squared {
        t_least = 1.0;
        least_squared = at_end;
    }
    if least_squared > most {
        return None;
    }
    low = 0.0;
    high = t_least;
    for _ in 0..SEARCH_STEPS {
        let middle = (low + high) * 0.5;
        if at(middle).squared <= most {
            high = middle;
        } else {
            low = middle;
        }
    }
    Some(hit_at(high, false, at(high), shape_radius, motion))
}

fn sweep_capsule_triangle(capsule: Capsule, motion: Point, triangle: Triangle) -> Option<SweepHit> {
    // Cheap bounds rejection first.
    for axis in 0..3 {
        let end0 = capsule.p0[axis] + motion[axis];
        let end1 = capsule.p1[axis] + motion[axis];
        let sweep_low = capsule.p0[axis].min(capsule.p1[axis]).min(end0).min(end1) - capsule.radius;
        let sweep_high = capsule.p0[axis].max(capsule.p1[axis]).max(end0).max(end1) + capsule.radius;
        let tri_low = triangle.a[axis].min(triangle.b[axis]).min(triangle.c[axis]);
        let tri_high = triangle.a[axis].max(triangle.b[axis]).max(triangle.c[axis]);
        if sweep_low > tri_high || sweep_high < tri_low {
            return None;
        }
    }
    sweep_against(capsule, motion, 0.0, |p0, p1| segment_to_triangle(p0, p1, triangle))
}

fn sweep_capsule_capsule(capsule: Capsule, motion: Point, other: Capsule) -> Option<SweepHit> {
    sweep_against(capsule, motion, other.radius, |p0, p1| {
        segments_closest(p0, p1, other.p0, other.p1)
    })
}

fn sweep_capsule_box(capsule: Capsule, motion: Point, half_extents: Point) -> Option<SweepHit> {
    sweep_against(capsule, motion, 0.0, |p0, p1| segment_to_box(p0, p1, half_extents))
}

// --- Pose transforms for queries ---

fn turn(pose: Pose, v: Point) -> Point {
    let m = pose.rotation;
    [
        (m[0] * v[0]) + (m[1] * v[1]) + (m[2] * v[2]),
        (m[3] * v[0]) + (m[4] * v[1]) + (m[5] * v[2]),
        (m[6] * v[0]) + (m[7] * v[1]) + (m[8] * v[2]),
    ]
}

fn unturn(pose: Pose, v: Point) -> Point {
    let mut out = [0.0f32; 3];
    for column in 0..3 {
        out[column] =
            (pose.rotation[column] * v[0]) + (pose.rotation[3 + column] * v[1]) + (pose.rotation[6 + column] * v[2]);
    }
    out
}

fn unapply(pose: Pose, point: Point) -> Point {
    unturn(pose, minus(point, pose.translation))
}

fn mesh_overlaps(capsule: Capsule, mesh: &TriangleMesh, pose: Pose) -> bool {
    let local = Capsule {
        p0: unapply(pose, capsule.p0),
        p1: unapply(pose, capsule.p1),
        radius: capsule.radius,
    };
    mesh.triangles.iter().any(|&indices| {
        let (i0, i1, i2) = (indices[0] as usize, indices[1] as usize, indices[2] as usize);
        i0 < mesh.points.len()
            && i1 < mesh.points.len()
            && i2 < mesh.points.len()
            && overlaps_capsule_triangle(
                local,
                Triangle {
                    a: mesh.points[i0],
                    b: mesh.points[i1],
                    c: mesh.points[i2],
                },
            )
    })
}

fn mesh_meets_box(mesh: &TriangleMesh, pose: Pose, centre: Point, half_extents: Point) -> bool {
    mesh.triangles.iter().any(|&indices| {
        let (i0, i1, i2) = (indices[0] as usize, indices[1] as usize, indices[2] as usize);
        i0 < mesh.points.len()
            && i1 < mesh.points.len()
            && i2 < mesh.points.len()
            && overlaps_triangle_box(
                Triangle {
                    a: apply(pose, mesh.points[i0]),
                    b: apply(pose, mesh.points[i1]),
                    c: apply(pose, mesh.points[i2]),
                },
                centre,
                half_extents,
            )
    })
}

fn any_shape_met(
    physics: &StaticPhysics,
    capsule: Capsule,
    mask: u32,
    mesh_met: impl Fn(&TriangleMesh, Pose) -> bool,
) -> bool {
    for actor in &physics.actors {
        for shape in &actor.shapes {
            if !meets(shape.groups_mask[0], mask) {
                continue;
            }
            let pose = compose(actor.global_pose, shape.local_pose);
            let met = if shape.kind == Kind::Mesh {
                usize::try_from(shape.mesh)
                    .ok()
                    .and_then(|idx| physics.meshes.get(idx))
                    .is_some_and(|mesh| mesh_met(mesh, pose))
            } else {
                overlaps_shape(capsule, shape.kind, shape.dimensions, shape.radius, shape.height, pose)
            };
            if met {
                return true;
            }
        }
    }
    false
}

/// Returns whether a capsule shares a point with a solid sphere, box or capsule placed by a pose.
///
/// Returns `false` for [`Kind::Mesh`], [`Kind::Convex`], or [`Kind::Unknown`].
pub fn overlaps_shape(capsule: Capsule, kind: Kind, dimensions: Point, radius: f32, height: f32, pose: Pose) -> bool {
    match kind {
        Kind::Sphere => overlaps_capsule_capsule(capsule, sphere_at(pose.translation, radius)),
        Kind::Capsule => overlaps_capsule_capsule(
            capsule,
            Capsule {
                p0: apply(pose, [0.0, -height * 0.5, 0.0]),
                p1: apply(pose, [0.0, height * 0.5, 0.0]),
                radius,
            },
        ),
        Kind::Box => overlaps_capsule_box(
            Capsule {
                p0: unapply(pose, capsule.p0),
                p1: unapply(pose, capsule.p1),
                radius: capsule.radius,
            },
            dimensions,
        ),
        Kind::Unknown | Kind::Convex | Kind::Mesh => false,
    }
}

/// Returns whether a capsule overlaps a level's static shapes that `mask` meets, as `PhysicsScene::OverlapCapsule`
/// (`0x0082EC20`) asks.
///
/// A mesh shape counts only where a triangle touches the capsule and also meets the AABB the engine adds: centred
/// between the caps' centres, half sizes `(radius, radius, p1.z - p0.z)`.
pub fn overlaps_static(physics: &StaticPhysics, capsule: Capsule, mask: u32) -> bool {
    let centre = [
        (capsule.p0[0] + capsule.p1[0]) * 0.5,
        (capsule.p0[1] + capsule.p1[1]) * 0.5,
        (capsule.p0[2] + capsule.p1[2]) * 0.5,
    ];
    let half = [capsule.radius, capsule.radius, capsule.p1[2] - capsule.p0[2]];
    any_shape_met(physics, capsule, mask, |mesh, pose| {
        mesh_overlaps(capsule, mesh, pose) && mesh_meets_box(mesh, pose, centre, half)
    })
}

/// Returns whether a sphere overlaps a level's static shapes that `mask` meets, as `PhysicsScene::OverlapSphere`
/// (`0x0082E980`) asks.
pub fn overlaps_sphere(physics: &StaticPhysics, centre: Point, radius: f32, mask: u32) -> bool {
    let sphere = sphere_at(centre, radius);
    any_shape_met(physics, sphere, mask, |mesh, pose| mesh_overlaps(sphere, mesh, pose))
}

/// Returns whether a capsule overlaps a placeable's shapes that `mask` meets.
pub fn overlaps_placeable(shapes: &[Shape], placed: Pose, capsule: Capsule, mask: u32) -> bool {
    shapes.iter().any(|shape| {
        meets(shape.mask, mask)
            && overlaps_shape(
                capsule,
                shape.kind,
                shape.dimensions,
                shape.radius,
                shape.height,
                compose(placed, local_pose_of(shape)),
            )
    })
}

fn placed_hit(pose: Pose, local: SweepHit) -> SweepHit {
    SweepHit {
        t: local.t,
        point: apply(pose, local.point),
        normal: turn(pose, local.normal),
        starts_inside: local.starts_inside,
    }
}

fn mesh_sweep(capsule: Capsule, motion: Point, mesh: &TriangleMesh, pose: Pose) -> Option<SweepHit> {
    let local = Capsule {
        p0: unapply(pose, capsule.p0),
        p1: unapply(pose, capsule.p1),
        radius: capsule.radius,
    };
    let local_motion = unturn(pose, motion);
    let mut earliest: Option<SweepHit> = None;
    for &indices in &mesh.triangles {
        let (i0, i1, i2) = (indices[0] as usize, indices[1] as usize, indices[2] as usize);
        if i0 >= mesh.points.len() || i1 >= mesh.points.len() || i2 >= mesh.points.len() {
            continue;
        }
        let tri = Triangle {
            a: mesh.points[i0],
            b: mesh.points[i1],
            c: mesh.points[i2],
        };
        if let Some(hit) = sweep_capsule_triangle(local, local_motion, tri)
            && earliest.is_none_or(|e| hit.t < e.t)
        {
            earliest = Some(hit);
        }
    }
    earliest.map(|hit| placed_hit(pose, hit))
}

/// Returns where a capsule moved by `motion` first touches a solid sphere, box or capsule placed by a pose.
///
/// Returns `None` for no touch, and for [`Kind::Mesh`], [`Kind::Convex`], or [`Kind::Unknown`].
pub fn sweep_shape(
    capsule: Capsule,
    motion: Point,
    kind: Kind,
    dimensions: Point,
    radius: f32,
    height: f32,
    pose: Pose,
) -> Option<SweepHit> {
    match kind {
        Kind::Sphere => sweep_capsule_capsule(capsule, motion, sphere_at(pose.translation, radius)),
        Kind::Capsule => sweep_capsule_capsule(
            capsule,
            motion,
            Capsule {
                p0: apply(pose, [0.0, -height * 0.5, 0.0]),
                p1: apply(pose, [0.0, height * 0.5, 0.0]),
                radius,
            },
        ),
        Kind::Box => {
            let local = sweep_capsule_box(
                Capsule {
                    p0: unapply(pose, capsule.p0),
                    p1: unapply(pose, capsule.p1),
                    radius: capsule.radius,
                },
                unturn(pose, motion),
                dimensions,
            )?;
            Some(placed_hit(pose, local))
        }
        Kind::Unknown | Kind::Convex | Kind::Mesh => None,
    }
}

/// Returns every shape of a level that `mask` meets and a capsule moved by `motion` touches, each at its first touch,
/// in actor/shape order (unsorted by `t`).
pub fn sweep_all_static(physics: &StaticPhysics, capsule: Capsule, motion: Point, mask: u32) -> Vec<ShapeHit> {
    let mut hits = Vec::new();
    for (a, actor) in physics.actors.iter().enumerate() {
        for (s, shape) in actor.shapes.iter().enumerate() {
            if !meets(shape.groups_mask[0], mask) {
                continue;
            }
            let pose = compose(actor.global_pose, shape.local_pose);
            let hit = if shape.kind == Kind::Mesh {
                usize::try_from(shape.mesh)
                    .ok()
                    .and_then(|idx| physics.meshes.get(idx))
                    .and_then(|mesh| mesh_sweep(capsule, motion, mesh, pose))
            } else {
                sweep_shape(
                    capsule,
                    motion,
                    shape.kind,
                    shape.dimensions,
                    shape.radius,
                    shape.height,
                    pose,
                )
            };
            if let Some(hit) = hit {
                hits.push(ShapeHit {
                    hit,
                    bits0: shape.groups_mask[0],
                    actor: a as i32,
                    room: actor.room,
                    shape: s as i32,
                });
            }
        }
    }
    hits
}

/// Returns every shape of a placeable that `mask` meets and a capsule moved by `motion` touches.
pub fn sweep_all_placeable(
    shapes: &[Shape],
    placed: Pose,
    capsule: Capsule,
    motion: Point,
    mask: u32,
) -> Vec<ShapeHit> {
    let mut hits = Vec::new();
    for (s, shape) in shapes.iter().enumerate() {
        if !meets(shape.mask, mask) {
            continue;
        }
        if let Some(hit) = sweep_shape(
            capsule,
            motion,
            shape.kind,
            shape.dimensions,
            shape.radius,
            shape.height,
            compose(placed, local_pose_of(shape)),
        ) {
            hits.push(ShapeHit {
                hit,
                bits0: shape.mask,
                actor: -1,
                room: -1,
                shape: s as i32,
            });
        }
    }
    hits
}

/// Returns where a sphere of `radius` stands touching the hit picked from a sweep's list: `point + normal * radius`.
///
/// The explore camera's wrapper (`0x006490B0`): on a tie the earlier hit stays. Returns `None` for an empty slice, or
/// if the chosen hit's point or normal has a `NaN`.
pub fn picked_centre(hits: &[ShapeHit], start: Point, radius: f32, pick: Pick) -> Option<Point> {
    let first = hits.first()?;
    let squared = |h: &ShapeHit| -> f32 {
        let mut sum = 0.0f32;
        for axis in 0..3 {
            let d = h.hit.point[axis] - start[axis];
            sum += d * d;
        }
        sum
    };
    let mut chosen = first;
    let mut chosen_distance = squared(chosen);
    for candidate in &hits[1..] {
        let distance = squared(candidate);
        let better = match pick {
            Pick::Nearest => distance < chosen_distance,
            Pick::Farthest => distance > chosen_distance,
        };
        if better {
            chosen = candidate;
            chosen_distance = distance;
        }
    }
    let mut centre = [0.0f32; 3];
    for axis in 0..3 {
        if chosen.hit.point[axis].is_nan() || chosen.hit.normal[axis].is_nan() {
            return None;
        }
        centre[axis] = chosen.hit.point[axis] + (chosen.hit.normal[axis] * radius);
    }
    Some(centre)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_opf(stream: &[u8], actors: &[ActorRecord], shapes: &[ShapeRecord]) -> Vec<u8> {
        let total = 8 + stream.len() + 4 + actors.len() * ACTOR_RECORD_SIZE + 4 + shapes.len() * SHAPE_RECORD_SIZE;
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(stream.len() as u32).to_le_bytes());
        out.extend_from_slice(stream);
        out.extend_from_slice(&(actors.len() as u32).to_le_bytes());
        for a in actors {
            out.extend_from_slice(&a.first.to_le_bytes());
            out.extend_from_slice(&a.second.to_le_bytes());
            out.extend_from_slice(&a.room.to_le_bytes());
            out.extend_from_slice(&a.sound.to_le_bytes());
        }
        out.extend_from_slice(&(shapes.len() as u32).to_le_bytes());
        for s in shapes {
            for w in s.words {
                out.extend_from_slice(&w.to_le_bytes());
            }
        }
        assert_eq!(out.len(), total);
        out
    }

    fn nxu_block(kind: u32, body: &[u8]) -> Vec<u8> {
        let len = (BLOCK_HEAD + body.len()) as u32;
        let mut out = Vec::with_capacity(len as usize);
        out.extend_from_slice(&BLOCK_MAGIC.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&BLOCK_END.to_le_bytes());
        out.extend_from_slice(body);
        out
    }

    fn nxu_string(s: &str) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        if !s.is_empty() {
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        }
        out
    }

    fn nxu_pose(pose: Pose) -> Vec<u8> {
        let mut out = Vec::with_capacity(48);
        for row in 0..3 {
            for col in 0..3 {
                out.extend_from_slice(&pose.rotation[row * 3 + col].to_le_bytes());
            }
            out.extend_from_slice(&pose.translation[row].to_le_bytes());
        }
        out
    }

    #[test]
    fn xml_opf_parses_meshes_actors_shapes_and_links_records() {
        let xml = r#"
<NXUSTREAM2>
  <NxuPhysicsCollection>
    <NxTriangleMeshDesc id="mesh_0">
      <NxSimpleTriangleMesh>
        <points>0 0 0  1 0 0  0 1 0</points>
        <triangles>0 1 2</triangles>
      </NxSimpleTriangleMesh>
    </NxTriangleMeshDesc>
    <NxSceneDesc>
      <NxActorDesc id="Actor_0" name="wall.GOB" hasBody="false" userProperties="0,0,1">
        <globalPose>1 0 0  0 1 0  0 0 1  10 20 30</globalPose>
        <group>5</group>
        <NxBoxShapeDesc dimensions="1 2 3">
          <NxShapeDesc name="box0">
            <localPose>1 0 0  0 1 0  0 0 1  0 0 1</localPose>
            <group>2</group>
            <NxGroupsMask bits0="32" bits1="0" bits2="0" bits3="0"/>
          </NxShapeDesc>
        </NxBoxShapeDesc>
        <NxTriangleMeshShapeDesc meshData="mesh_0">
          <NxShapeDesc name="mesh0">
            <NxGroupsMask bits0="36"/>
          </NxShapeDesc>
        </NxTriangleMeshShapeDesc>
      </NxActorDesc>
    </NxSceneDesc>
  </NxuPhysicsCollection>
</NXUSTREAM2>"#;
        let bytes = frame_opf(
            xml.as_bytes(),
            &[ActorRecord {
                first: -1,
                second: 0,
                room: 1101,
                sound: 3,
            }],
            &[ShapeRecord { words: [1, 2, 3] }, ShapeRecord { words: [4, 5, 6] }],
        );
        let phys = static_physics_of(&bytes).expect("valid xml opf");
        assert!(phys.xml);
        assert!(!phys.binary);
        assert_eq!(phys.meshes.len(), 1);
        assert_eq!(phys.meshes[0].id, "mesh_0");
        assert_eq!(phys.meshes[0].points.len(), 3);
        assert_eq!(phys.meshes[0].triangles, vec![[0, 1, 2]]);
        assert_eq!(phys.actors.len(), 1);
        let a = &phys.actors[0];
        assert_eq!(
            (a.id.as_str(), a.name.as_str(), a.has_body),
            ("Actor_0", "wall.GOB", false)
        );
        assert_eq!((a.record, a.room, a.group), (0, 1101, 5));
        assert_eq!(a.global_pose.translation, [10.0, 20.0, 30.0]);
        assert_eq!(a.shapes.len(), 2);
        assert_eq!(a.shapes[0].kind, Kind::Box);
        assert_eq!(a.shapes[0].dimensions, [1.0, 2.0, 3.0]);
        assert_eq!(a.shapes[0].name, "box0");
        assert_eq!(a.shapes[0].groups_mask[0], 32);
        assert_eq!(a.shapes[0].record, 0);
        assert_eq!(a.shapes[1].kind, Kind::Mesh);
        assert_eq!(a.shapes[1].mesh, 0);
        assert_eq!(a.shapes[1].record, 1);
    }

    #[test]
    fn binary_nxu_sdk_272_parses_actor_and_mesh() {
        let mut simple = Vec::new();
        simple.extend_from_slice(&3u32.to_le_bytes());
        for p in [[0.0f32, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]] {
            for f in p {
                simple.extend_from_slice(&f.to_le_bytes());
            }
        }
        simple.extend_from_slice(&1u32.to_le_bytes());
        for idx in [0u16, 1, 2] {
            simple.extend_from_slice(&idx.to_le_bytes());
        }
        simple.extend_from_slice(&MESH_FLAG_16_BIT.to_le_bytes());
        let simple_blk = nxu_block(7, &simple);

        let mut mesh_body = nxu_string("m0");
        mesh_body.extend_from_slice(&simple_blk);
        let mesh_blk = nxu_block(9, &mesh_body);

        let mut mask_body = Vec::new();
        for w in [STATIC_GEOMETRY, 0, 0, 0] {
            mask_body.extend_from_slice(&w.to_le_bytes());
        }
        let mask_blk = nxu_block(17, &mask_body);

        let mut sdesc_body = nxu_string("");
        sdesc_body.extend_from_slice(&nxu_string("floor"));
        sdesc_body.extend_from_slice(&nxu_pose(Pose::default()));
        sdesc_body.extend_from_slice(&[0u8; 20]);
        sdesc_body.extend_from_slice(&5u32.to_le_bytes());
        sdesc_body.extend_from_slice(&mask_blk);
        let sdesc_blk = nxu_block(31, &sdesc_body);

        let mut mshape_body = nxu_string("m0");
        mshape_body.extend_from_slice(&sdesc_blk);
        let mshape_blk = nxu_block(38, &mshape_body);

        let mut actor_body = nxu_string("Actor_0");
        actor_body.extend_from_slice(&nxu_string("0,0"));
        actor_body.extend_from_slice(&0u32.to_le_bytes());
        actor_body.extend_from_slice(&nxu_string("floor.GOB"));
        actor_body.extend_from_slice(&nxu_pose(Pose {
            translation: [1.0, 2.0, 3.0],
            ..Pose::default()
        }));
        actor_body.extend_from_slice(&[0u8; 24]);
        actor_body.extend_from_slice(&5u32.to_le_bytes());
        actor_body.extend_from_slice(&mshape_blk);
        let actor_blk = nxu_block(41, &actor_body);

        let mut stream = Vec::new();
        stream.extend_from_slice(b"NXUSTREAM\0\0");
        stream.extend_from_slice(&272u32.to_le_bytes());
        stream.extend_from_slice(&102u32.to_le_bytes());
        stream.extend_from_slice(&mesh_blk);
        stream.extend_from_slice(&actor_blk);

        let bytes = frame_opf(
            &stream,
            &[ActorRecord {
                first: -1,
                second: 0,
                room: 42,
                sound: 1,
            }],
            &[ShapeRecord { words: [7, 8, 9] }],
        );
        let phys = static_physics_of(&bytes).expect("valid binary opf");
        assert!(!phys.xml);
        assert!(phys.binary);
        assert_eq!(phys.meshes.len(), 1);
        assert_eq!(phys.meshes[0].triangles, vec![[0, 1, 2]]);
        assert_eq!(phys.actors.len(), 1);
        assert_eq!(phys.actors[0].room, 42);
        assert_eq!(phys.actors[0].shapes.len(), 1);
        assert_eq!(phys.actors[0].shapes[0].kind, Kind::Mesh);
        assert_eq!(phys.actors[0].shapes[0].mesh, 0);
        assert_eq!(phys.actors[0].shapes[0].groups_mask[0], STATIC_GEOMETRY);
    }

    #[test]
    fn cooked_mesh_reads_byte_short_and_word_indices() {
        for (flags, width) in [(0x8u32, 1usize), (0x10u32, 2usize), (0u32, 4usize)] {
            let mut stream = Vec::new();
            stream.extend_from_slice(b"NXS\x01MESH");
            stream.extend_from_slice(&1u32.to_le_bytes());
            stream.extend_from_slice(&flags.to_le_bytes());
            stream.extend_from_slice(&[0u8; 12]); // threshold, axis, extent
            stream.extend_from_slice(&3u32.to_le_bytes());
            stream.extend_from_slice(&1u32.to_le_bytes());
            for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
                for f in p {
                    stream.extend_from_slice(&f.to_le_bytes());
                }
            }
            for idx in [0u32, 1, 2] {
                match width {
                    1 => stream.push(idx as u8),
                    2 => stream.extend_from_slice(&(idx as u16).to_le_bytes()),
                    _ => stream.extend_from_slice(&idx.to_le_bytes()),
                }
            }
            let mesh = cooked_mesh_of(&stream).expect("valid cooked mesh");
            assert_eq!(mesh.points.len(), 3);
            assert_eq!(mesh.triangles, vec![[0, 1, 2]]);
        }
        assert!(cooked_mesh_of(b"not a mesh").is_none());
    }

    #[test]
    fn overlap_and_sweep_against_box_and_picked_centre() {
        let mut phys = StaticPhysics::default();
        phys.actors.push(Actor {
            room: 7,
            shapes: vec![StaticShape {
                kind: Kind::Box,
                dimensions: [1.0, 1.0, 1.0],
                local_pose: Pose {
                    translation: [5.0, 0.0, 0.0],
                    ..Pose::default()
                },
                groups_mask: [STATIC_GEOMETRY, 0, 0, 0],
                ..StaticShape::default()
            }],
            ..Actor::default()
        });

        assert!(overlaps_sphere(&phys, [3.8, 0.0, 0.0], 0.25, STATIC_GEOMETRY));
        assert!(!overlaps_sphere(&phys, [3.5, 0.0, 0.0], 0.25, STATIC_GEOMETRY));
        assert!(!overlaps_sphere(&phys, [3.8, 0.0, 0.0], 0.25, PLACEABLES));

        let cap = swept_capsule([0.0, 0.0, 0.0], 0.5);
        let hits = sweep_all_static(&phys, cap, [10.0, 0.0, 0.0], STATIC_GEOMETRY);
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].actor, hits[0].room, hits[0].shape), (0, 7, 0));
        // Box front face is at x = 4.0; capsule of radius 0.5 hits at x = 3.5 -> t = 0.35.
        assert!((hits[0].hit.t - 0.35).abs() < 1e-4);
        assert!((hits[0].hit.point[0] - 4.0).abs() < 1e-4);
        assert!((hits[0].hit.normal[0] + 1.0).abs() < 1e-4);

        let centre = picked_centre(&hits, cap.p0, 0.5, Pick::Nearest).expect("centre");
        assert!((centre[0] - 3.5).abs() < 1e-4);
        assert!(picked_centre(&[], cap.p0, 0.5, Pick::Nearest).is_none());
    }

    #[test]
    fn pose_compose_and_quaternion() {
        // 90 degrees about Z: (1, 0, 0) -> (0, 1, 0).
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let p = pose_of([0.0, 0.0, s, s], [1.0, 2.0, 3.0]);
        let moved = apply(p, [1.0, 0.0, 0.0]);
        assert!((moved[0] - 1.0).abs() < 1e-5);
        assert!((moved[1] - 3.0).abs() < 1e-5);
        assert!((moved[2] - 3.0).abs() < 1e-5);
    }
}
