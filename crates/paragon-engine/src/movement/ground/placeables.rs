//! Placeable shapes, trigger boxes, and animated kinematic actors.

use super::{Ground, GroundScene};
use crate::scripting::install_data::InstallData;
use crate::scripting::rules::RulesReplaced;
use crate::vector::ToGlam;
use bevy::platform::collections::HashMap;
use bevy::platform::collections::hash_map::Entry;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::world::ActiveHero;
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::objects::placeables::Shapes;
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_data::tables::Tables;
use paragon_formats::collision::{Kind, Pose, Shape, apply, compose, pose_of, shapes_of, shapes_of_with_model};
use std::collections::VecDeque;
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// World-space axis-aligned bounding box for fast broadphase rejection in [`Ground::placeable_contacts_into`].
#[derive(Clone, Copy, Debug)]
pub(super) struct Aabb {
    pub(super) min: Vec3,
    pub(super) max: Vec3,
}

impl Aabb {
    pub(super) const EMPTY: Self = Self {
        min: Vec3::splat(f32::INFINITY),
        max: Vec3::splat(f32::NEG_INFINITY),
    };

    #[inline]
    pub(super) fn intersects(self, other: Self) -> bool {
        self.min.x <= other.max.x
            && self.max.x >= other.min.x
            && self.min.y <= other.max.y
            && self.max.y >= other.min.y
            && self.min.z <= other.max.z
            && self.max.z >= other.min.z
    }

    #[inline]
    pub(super) fn grown(self, margin: f32) -> Self {
        let m = Vec3::splat(margin);
        Self {
            min: self.min - m,
            max: self.max + m,
        }
    }

    #[inline]
    fn expand(&mut self, other: Self) {
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
    }
}

/// A placeable in the scene: the script object it belongs to, whether it blocks sight (`CCPlaceable::BlocksSight`:
/// placeable base type 1 or 8), and what its physics object holds that the trigger report asks
/// ([`Ground::placeable_contacts_into`]): its shapes, cached world poses/AABBs, the groups mask last written over its
/// shapes, and whether its shapes are in the scene. The scene's own queries hold the same state in the collision scene,
/// written together ([`Ground::apply_shapes`]).
pub(super) struct Prop {
    pub(super) owner: u32,
    pub(super) blocks_sight: bool,
    /// Where it is placed: its place, turned by its facing.
    pub(super) placed: Pose,
    /// Its `.phy`'s shapes (boxes, spheres, capsules, and meshes), each posed under its node; box shapes also carry
    /// their box index for trigger twins (`CreateTriggerShapes` 0x00820120).
    pub(super) shapes: Vec<PropShape>,
    /// Union world-space AABB of all `Own` shapes in this prop (updated whenever `placed` or a kinematic `node` moves).
    pub(super) world_aabb: Aabb,
    /// The mask `SetGroupsMask` (0x0081E5F0) last wrote over every shape, twins included; none while each keeps its own
    /// ([`paragon_core::world::objects::placeables::Shapes::written_mask`]).
    pub(super) written: Option<u32>,
    /// Whether its shapes are in the scene ([`paragon_core::world::objects::placeables::Shapes::in_scene`]).
    pub(super) on: bool,
    /// Its kinematic actors' nodes ([`KinematicNode`]), which [`kinematic_shapes`] binds the drawn model's nodes to.
    kinematic: Option<Arc<[KinematicNode]>>,
}

impl Prop {
    fn refresh_bounds(&mut self) {
        let mut bounds = Aabb::EMPTY;
        for s in &self.shapes {
            bounds.expand(s.world_aabb);
        }
        self.world_aabb = bounds;
    }
}

/// Geometry of a placeable's `.phy` shape.
#[derive(Clone)]
pub(super) enum PropShapeKind {
    Box {
        half_extents: Vec3,
        box_index: u32,
    },
    Sphere {
        radius: f32,
    },
    Capsule {
        radius: f32,
        height: f32,
    },
    Mesh {
        mesh: Arc<paragon_formats::collision::TriangleMesh>,
    },
}

/// One shape of a placeable's `.phy` as its actor holds it.
pub(super) struct PropShape {
    /// The model node it hangs under, lower case, where that node's actor is kinematic (a door's leaf) and follows it
    /// ([`Ground::set_node_pose`]).
    pub(super) follows: Option<String>,
    /// Its node's pose in the model: the `.mmh`'s rest pose, or where a kinematic node now is.
    pub(super) node: Pose,
    /// Its own pose under its node, the `.phy`'s (with a capsule stood up along its local Y axis).
    pub(super) local: Pose,
    /// Cached world-space pose (`placed * node * local`), refreshed on add, root pose updates, and kinematic updates.
    pub(super) world_pose: Pose,
    /// Cached world-space AABB of the `Own` geometry at `world_pose`.
    pub(super) world_aabb: Aabb,
    pub(super) kind: PropShapeKind,
    /// Its own groups mask, the `.phy`'s bits0.
    pub(super) own: u32,
    /// Current world-space linear velocity (m/s) of this shape's actor; zero for static or resting placeables.
    pub(super) velocity: Vec3,
}

impl PropShape {
    pub(super) fn new(
        placed: Pose,
        follows: Option<String>,
        node: Pose,
        local: Pose,
        kind: PropShapeKind,
        own: u32,
        velocity: Vec3,
    ) -> Self {
        let world_pose = compose(placed, compose(node, local));
        let world_aabb = shape_world_aabb(&kind, world_pose);
        Self {
            follows,
            node,
            local,
            world_pose,
            world_aabb,
            kind,
            own,
            velocity,
        }
    }

    fn refresh_world(&mut self, placed: Pose) {
        self.world_pose = compose(placed, compose(self.node, self.local));
        self.world_aabb = shape_world_aabb(&self.kind, self.world_pose);
    }
}

fn shape_world_aabb(kind: &PropShapeKind, pose: Pose) -> Aabb {
    let centre = Vec3::from_array(pose.translation);
    let r = pose.rotation;
    match kind {
        PropShapeKind::Box { half_extents, .. } => {
            let h = *half_extents;
            let ext = Vec3::new(
                r[0].abs() * h.x + r[1].abs() * h.y + r[2].abs() * h.z,
                r[3].abs() * h.x + r[4].abs() * h.y + r[5].abs() * h.z,
                r[6].abs() * h.x + r[7].abs() * h.y + r[8].abs() * h.z,
            );
            Aabb {
                min: centre - ext,
                max: centre + ext,
            }
        }
        PropShapeKind::Sphere { radius } => {
            let ext = Vec3::splat(radius.max(0.0));
            Aabb {
                min: centre - ext,
                max: centre + ext,
            }
        }
        PropShapeKind::Capsule { radius, height } => {
            let half = height * 0.5;
            // Local Y axis of the capsule in world space is column 1 of row-major `pose.rotation`.
            let axis = Vec3::new(r[1] * half, r[4] * half, r[7] * half).abs();
            let ext = axis + Vec3::splat(radius.max(0.0));
            Aabb {
                min: centre - ext,
                max: centre + ext,
            }
        }
        PropShapeKind::Mesh { mesh } => {
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = Vec3::splat(f32::NEG_INFINITY);
            for &p in &mesh.points {
                let w = Vec3::from_array(apply(pose, p));
                min = min.min(w);
                max = max.max(w);
            }
            Aabb { min, max }
        }
    }
}

/// A node a placeable's kinematic shapes hang under: its name as the `.phy` gives it, the actor's name
/// `PhysicsObject::FindActorByLooseName` (0x008398F0) compares a model node's with, and the collision scene's key for
/// it, lower case (`Collision::prop_nodes`, [`Ground::set_node_pose`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KinematicNode {
    pub(crate) actor: String,
    pub(crate) key: String,
}

/// A `.phy` shape pre-parsed once per placeable model, ready to instantiate into [`PropShape`].
struct ParsedShape {
    node_name: String,
    node_frame: Pose,
    local: Pose,
    kind: PropShapeKind,
    own: u32,
}

/// A placeable model's `.phy`/`.mmh` parsed once and cached per `(appearance, corpse_model)`.
struct ParsedModel {
    phy: Vec<u8>,
    mmh: Vec<u8>,
    has_model: bool,
    shapes: Vec<ParsedShape>,
    /// All shape node names from the `.phy` (including shapes skipped as Convex/Unknown), for `kinematic_nodes_of`.
    node_names: Vec<String>,
    groups_mask: u32,
}

impl ParsedModel {
    fn parse(phy: Vec<u8>, mmh: Vec<u8>, is_corpse_bag: bool) -> Self {
        let has_model = !mmh.is_empty();
        let (mut shapes, node_names, groups_mask) = parse_phy_and_mmh(&phy, &mmh);
        if is_corpse_bag {
            // Shipped decayed bone-pile colliders (`plc_spiderbones_0`, `plc_dogbones_0`,
            // `plc_bearbones_0`) are 3..7 mm thin flat boxes that sink beneath sloped terrain.
            // Give them a minimum pickable vertical thickness above the floor plane.
            for shape in &mut shapes {
                if let PropShapeKind::Box { half_extents, .. } = &mut shape.kind
                    && half_extents[2] < 0.15
                {
                    half_extents[2] = 0.20;
                    shape.local.translation[2] = shape.local.translation[2].max(0.18);
                }
            }
        }
        Self {
            phy,
            mmh,
            has_model,
            shapes,
            node_names,
            groups_mask,
        }
    }

    fn instantiate_shapes(&self, placed: Pose, keys: &[String]) -> Vec<PropShape> {
        self.shapes
            .iter()
            .map(|s| {
                let follows = self
                    .has_model
                    .then(|| keys.iter().find(|key| key.eq_ignore_ascii_case(&s.node_name)).cloned())
                    .flatten();
                PropShape::new(
                    placed,
                    follows,
                    s.node_frame,
                    s.local,
                    s.kind.clone(),
                    s.own,
                    Vec3::ZERO,
                )
            })
            .collect()
    }
}

/// Parses `.phy` and optional `.mmh` once via `paragon_formats::collision::shapes_of_with_model` (or `shapes_of`),
/// returning instantiated shape descriptors, all shape node names, and the physics object's groups mask.
fn parse_phy_and_mmh(phy: &[u8], mmh: &[u8]) -> (Vec<ParsedShape>, Vec<String>, u32) {
    let Ok(file) = paragon_formats::gff4::File::parse(phy) else {
        return (Vec::new(), Vec::new(), 0);
    };
    let model = if mmh.is_empty() {
        None
    } else {
        paragon_formats::model::read(mmh).ok()
    };
    let raw = match &model {
        Some(m) => shapes_of_with_model(&file, m),
        None => shapes_of(&file),
    };
    let nodes = model.as_ref().map_or(&[][..], |m| m.nodes.as_slice());
    let groups_mask = groups_mask_of(&raw, nodes);
    let node_names: Vec<String> = raw.iter().map(|s| s.node.clone()).collect();
    let mut box_index = 0u32;
    let mut parsed = Vec::with_capacity(raw.len());
    for s in raw {
        let kind = match s.kind {
            Kind::Box => {
                let idx = box_index;
                box_index += 1;
                PropShapeKind::Box {
                    half_extents: Vec3::from_array(s.dimensions),
                    box_index: idx,
                }
            }
            Kind::Sphere => PropShapeKind::Sphere { radius: s.radius },
            Kind::Capsule => PropShapeKind::Capsule {
                radius: s.radius,
                height: s.height,
            },
            Kind::Mesh => {
                if s.mesh.triangles.is_empty() {
                    continue;
                }
                PropShapeKind::Mesh { mesh: Arc::new(s.mesh) }
            }
            Kind::Convex | Kind::Unknown => continue,
        };
        let mut local = pose_of(s.rotation, s.position);
        if s.kind == Kind::Capsule {
            const HALF_ROOT_2: f32 = std::f32::consts::FRAC_1_SQRT_2;
            local = compose(
                local,
                pose_of(
                    [-HALF_ROOT_2, 0.0, 0.0, HALF_ROOT_2],
                    [0.0, 0.0, s.radius + s.height * 0.5],
                ),
            );
        }
        parsed.push(ParsedShape {
            node_name: s.node,
            node_frame: s.frame,
            local,
            kind,
            own: s.mask,
        });
    }
    (parsed, node_names, groups_mask)
}

fn groups_mask_of(shapes: &[Shape], nodes: &[paragon_formats::model::Node]) -> u32 {
    if shapes.is_empty() {
        return 0;
    }
    let mut actors = vec![0u32; nodes.len()];
    let mut others: Vec<(&str, u32)> = Vec::new();
    for shape in shapes.iter().filter(|s| s.kind != Kind::Unknown) {
        if let Some(at) = nodes.iter().position(|n| n.name == shape.node) {
            actors[at] |= shape.mask;
        } else if let Some(other) = others.iter_mut().find(|o| o.0 == shape.node) {
            other.1 |= shape.mask;
        } else {
            others.push((&shape.node, shape.mask));
        }
    }
    nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.parent.is_none())
        .find_map(|(at, _)| model_mask(nodes, &actors, at))
        .or_else(|| others.into_iter().map(|(_, mask)| mask).find(|&mask| mask != 0))
        .unwrap_or(0)
}

fn model_mask(nodes: &[paragon_formats::model::Node], actors: &[u32], at: usize) -> Option<u32> {
    nodes[at]
        .children
        .iter()
        .find_map(|&child| model_mask(nodes, actors, child))
        .or_else(|| (actors[at] != 0).then_some(actors[at]))
}

/// The kinematic nodes of a placeable's `.phy` for the collision scene's keys `keys` (lower case): each key with the
/// node name the file gives the shapes under it, the first of the file's order; a key no shape's node gives is its own
/// name.
fn kinematic_nodes_of(node_names: &[String], keys: Vec<String>) -> Arc<[KinematicNode]> {
    keys.into_iter()
        .map(|key| KinematicNode {
            actor: node_names
                .iter()
                .find(|name| name.eq_ignore_ascii_case(&key))
                .cloned()
                .unwrap_or_else(|| key.clone()),
            key,
        })
        .collect()
}

impl Ground {
    /// A placeable's shapes in the scene, turned `turn` about its place, on or off, each keeping its own mask; its
    /// owner (the script object `owner`), whether it blocks sight and its shapes are kept for the rays' owners and the
    /// trigger report. The prop's number, none for no shapes.
    pub fn add_placeable(
        &self,
        owner: u32,
        phy: &[u8],
        mmh: &[u8],
        position: [f32; 3],
        turn: [f32; 4],
        on: bool,
        blocks_sight: bool,
    ) -> Option<u32> {
        let mut c = self.0.collision.write().ok()?;
        let prop = c.add_prop(phy, mmh, position, turn)?;
        c.set_prop_enabled(prop, on);
        let keys = c.prop_nodes(prop);
        let (parsed_shapes, node_names, _) = parse_phy_and_mmh(phy, mmh);
        let placed = pose_of(turn, position);
        let has_model = !mmh.is_empty();
        let shapes: Vec<PropShape> = parsed_shapes
            .into_iter()
            .map(|s| {
                let follows = has_model
                    .then(|| keys.iter().find(|key| key.eq_ignore_ascii_case(&s.node_name)).cloned())
                    .flatten();
                PropShape::new(placed, follows, s.node_frame, s.local, s.kind, s.own, Vec3::ZERO)
            })
            .collect();
        self.register_prop(prop, owner, blocks_sight, placed, shapes, on, &node_names, keys);
        Some(prop)
    }

    fn add_placeable_parsed(
        &self,
        owner: u32,
        parsed: &ParsedModel,
        position: [f32; 3],
        turn: [f32; 4],
        on: bool,
        blocks_sight: bool,
    ) -> Option<u32> {
        let mut c = self.0.collision.write().ok()?;
        let prop = c.add_prop(&parsed.phy, &parsed.mmh, position, turn)?;
        c.set_prop_enabled(prop, on);
        let keys = c.prop_nodes(prop);
        let placed = pose_of(turn, position);
        let shapes = parsed.instantiate_shapes(placed, &keys);
        self.register_prop(prop, owner, blocks_sight, placed, shapes, on, &parsed.node_names, keys);
        Some(prop)
    }

    #[allow(clippy::too_many_arguments)]
    fn register_prop(
        &self,
        prop: u32,
        owner: u32,
        blocks_sight: bool,
        placed: Pose,
        shapes: Vec<PropShape>,
        on: bool,
        node_names: &[String],
        keys: Vec<String>,
    ) {
        let mut entry = Prop {
            owner,
            blocks_sight,
            placed,
            shapes,
            world_aabb: Aabb::EMPTY,
            written: None,
            on,
            kinematic: (!keys.is_empty()).then(|| kinematic_nodes_of(node_names, keys)),
        };
        entry.refresh_bounds();
        if let Ok(mut props) = self.0.props.lock() {
            props.insert(prop, entry);
        }
    }

    /// Puts a placeable's shapes in the scene as `shapes` says (`CCPlaceable::SetCollisionBlocking` 0x0074D350 and a
    /// placeable's activity, [`Shapes::in_scene`] and [`Shapes::written_mask`]), in the collision scene and in what the
    /// trigger report asks alike; `model` is its `.phy` and `.mmh`, whose physics object's groups mask a blocking
    /// door's shapes get ([`paragon_assets::physics_object_get_groups_mask`]).
    pub fn apply_shapes(&self, prop: u32, shapes: Shapes, model: Option<&(Vec<u8>, Vec<u8>)>) {
        let written = shapes
            .written_mask(|| model.map_or(0, |(phy, mmh)| paragon_assets::physics_object_get_groups_mask(phy, mmh)));
        self.write_prop_shapes(prop, shapes.in_scene(), written);
    }

    fn apply_shapes_mask(&self, prop: u32, shapes: Shapes, groups_mask: u32) {
        let written = shapes.written_mask(|| groups_mask);
        self.write_prop_shapes(prop, shapes.in_scene(), written);
    }

    fn write_prop_shapes(&self, prop: u32, in_scene: bool, written: Option<u32>) {
        if let Ok(mut c) = self.0.collision.write() {
            c.set_prop_enabled(prop, in_scene);
            // The collision scene's 0 is "each shape its own".
            c.set_prop_mask(prop, written.unwrap_or(0));
        }
        if let Ok(mut props) = self.0.props.lock()
            && let Some(p) = props.get_mut(&prop)
        {
            p.on = in_scene;
            p.written = written;
        }
    }

    /// Updates a placeable's root position and orientation in both native collision and cached trigger shapes.
    pub fn set_prop_pose(&self, prop: u32, position: [f32; 3], turn: [f32; 4]) {
        if let Ok(mut c) = self.0.collision.write() {
            c.set_prop_pose(prop, position, turn);
        }
        if let Ok(mut props) = self.0.props.lock()
            && let Some(p) = props.get_mut(&prop)
        {
            let placed = pose_of(turn, position);
            p.placed = placed;
            for s in &mut p.shapes {
                s.refresh_world(placed);
            }
            p.refresh_bounds();
        }
    }

    /// The nodes a placeable's kinematic shapes hang under, each by its `.phy` name and its scene key
    /// ([`KinematicNode`]).
    #[cfg(test)]
    pub(crate) fn kinematic_nodes(&self, prop: u32) -> Vec<KinematicNode> {
        self.0
            .props
            .lock()
            .ok()
            .and_then(|props| Some(props.get(&prop)?.kinematic.as_deref()?.to_vec()))
            .unwrap_or_default()
    }

    /// A placeable's kinematic shapes under `node` (lower case) put where the node now is in the model
    /// (`Collision::set_prop_node_pose`), its boxes' trigger twins with them: a twin is a shape of its box's actor
    /// (`CreateTriggerShapes` 0x00820120), which `PhysicsActor::SetGlobalPose` (0x0081E860) moves whole.
    pub fn set_node_pose(&self, prop: u32, node: &str, turn: Quat, at: Vec3) {
        self.set_node_pose_with_dt(prop, node, turn, at, 0.0);
    }

    /// Updates a kinematic node pose and computes world-space linear velocity when `dt > 0.0`.
    pub fn set_node_pose_with_dt(&self, prop: u32, node: &str, turn: Quat, at: Vec3, dt: f32) {
        if let Ok(mut c) = self.0.collision.write() {
            c.set_prop_node_pose(prop, node, turn.to_array(), at.to_array());
        }
        if let Ok(mut props) = self.0.props.lock()
            && let Some(p) = props.get_mut(&prop)
        {
            let pose = pose_of(turn.to_array(), at.to_array());
            let placed = p.placed;
            let mut updated = false;
            for s in p.shapes.iter_mut().filter(|s| s.follows.as_deref() == Some(node)) {
                let old_world = Vec3::from_array(s.world_pose.translation);
                s.node = pose;
                s.refresh_world(placed);
                let new_world = Vec3::from_array(s.world_pose.translation);
                s.velocity = if dt > 0.0 {
                    (new_world - old_world) / dt
                } else {
                    Vec3::ZERO
                };
                updated = true;
            }
            if updated {
                p.refresh_bounds();
            }
        }
    }

    /// Resets the linear velocity of kinematic shapes under `node` to zero when the node rests.
    fn clear_node_velocity(&self, prop: u32, node: &str) {
        if let Ok(mut props) = self.0.props.lock()
            && let Some(p) = props.get_mut(&prop)
        {
            for s in p.shapes.iter_mut().filter(|s| s.follows.as_deref() == Some(node)) {
                s.velocity = Vec3::ZERO;
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn insert_test_prop(&self, owner: u32, position: [f32; 3], shapes: Vec<TestPropShape>) -> u32 {
        let mut props = self.0.props.lock().unwrap();
        let id = props.keys().copied().max().map_or(0, |k| k + 1);
        let placed = pose_of([0.0, 0.0, 0.0, 1.0], position);
        let mut box_index = 0u32;
        let built = shapes
            .into_iter()
            .map(|s| {
                let kind = match s.kind {
                    TestPropShapeKind::Box(half_extents) => {
                        let idx = box_index;
                        box_index += 1;
                        PropShapeKind::Box {
                            half_extents: Vec3::from_array(half_extents),
                            box_index: idx,
                        }
                    }
                    TestPropShapeKind::Sphere(radius) => PropShapeKind::Sphere { radius },
                    TestPropShapeKind::Capsule { radius, height } => PropShapeKind::Capsule { radius, height },
                    TestPropShapeKind::Mesh(mesh) => PropShapeKind::Mesh { mesh: Arc::new(mesh) },
                };
                PropShape::new(
                    placed,
                    s.follows,
                    Pose::default(),
                    pose_of([0.0, 0.0, 0.0, 1.0], s.local_position),
                    kind,
                    s.mask,
                    Vec3::from_array(s.velocity),
                )
            })
            .collect();
        let mut prop = Prop {
            owner,
            blocks_sight: false,
            placed,
            shapes: built,
            world_aabb: Aabb::EMPTY,
            written: None,
            on: true,
            kinematic: None,
        };
        prop.refresh_bounds();
        props.insert(id, prop);
        id
    }
}

#[cfg(test)]
pub(crate) enum TestPropShapeKind {
    Box([f32; 3]),
    Sphere(f32),
    Capsule { radius: f32, height: f32 },
    Mesh(paragon_formats::collision::TriangleMesh),
}

#[cfg(test)]
pub(crate) struct TestPropShape {
    pub(crate) kind: TestPropShapeKind,
    pub(crate) local_position: [f32; 3],
    pub(crate) mask: u32,
    pub(crate) velocity: [f32; 3],
    pub(crate) follows: Option<String>,
}

type PhysicsModels = HashMap<i32, HashMap<String, Option<ParsedModel>>>;

#[derive(Default)]
pub(crate) struct PlaceableModels {
    physics: PhysicsModels,
    corpse_names: HashMap<i32, Option<String>>,
}

pub(crate) enum AddedPlaceable {
    Empty {
        corpse_tried: bool,
    },
    Prop {
        prop: u32,
        shapes: Shapes,
        position: [f32; 3],
        turn: [f32; 4],
    },
}

#[derive(Default)]
pub(crate) struct PlaceableSyncState {
    added: HashMap<u32, AddedPlaceable>,
    scene: std::sync::Weak<GroundScene>,
    last_hero_area: Option<u32>,
}

type PlaceableRow<'a> = (
    &'a ObjectId,
    &'a Object,
    &'a Place,
    &'a ModelState,
    Option<&'a Activity>,
    Option<&'a Placeable>,
);

type PlaceableChangeFilter = (
    With<Placeable>,
    Or<(
        Changed<Activity>,
        Changed<Placeable>,
        Changed<ModelState>,
        Changed<Place>,
        Added<Object>,
    )>,
);

/// Each placeable's shapes in the scene, a door's switched by its state. All again where the scene is new (an area
/// entered) or the hero changes areas; otherwise driven by ECS change detection on placeable components.
#[allow(clippy::too_many_arguments)]
pub(crate) fn placeable_shapes(
    hero: Option<Res<ActiveHero>>,
    table: Option<Res<Objects>>,
    rules_replaced: Option<Res<RulesReplaced>>,
    places: Query<&Place>,
    all_placeables: Query<PlaceableRow<'static>>,
    changed_placeables: Query<Entity, PlaceableChangeFilter>,
    mut removed_objects: RemovedComponents<Object>,
    mut removed_placeables: RemovedComponents<Placeable>,
    install: Res<crate::world::level::Install>,
    ground: Option<Res<Ground>>,
    mut state: Local<PlaceableSyncState>,
    mut models: Local<PlaceableModels>,
) {
    let install_changed = install.is_changed();
    if install_changed {
        models.corpse_names.clear();
        models.physics.clear();
    }
    let (Some(hero), Some(table), Some(ground)) = (hero, table, ground.as_deref()) else {
        return;
    };
    let replaced = ground.replaces(&mut state.scene);
    if replaced {
        state.added.clear();
    }
    let hero_area = table
        .entity(hero.0)
        .and_then(|entity| places.get(entity).ok())
        .map(|place| place.area);
    let area_changed = hero_area != state.last_hero_area;
    state.last_hero_area = hero_area;
    let rules_changed = rules_replaced.is_some_and(|r| r.is_changed());
    let has_removed = removed_objects.read().count() > 0 || removed_placeables.read().count() > 0;
    let full_pass = replaced || area_changed || rules_changed || install_changed;
    if !full_pass && !has_removed && changed_placeables.is_empty() {
        return;
    }

    let PlaceableModels { physics, corpse_names } = &mut *models;
    let added = &mut state.added;

    // A placeable destroyed or relocated out of the hero's area takes its shapes with it (#296: the Alienage's gate,
    // removed when dead; a bricked wall DestroyObject takes; or SetLocation moving a placeable to another area).
    added.retain(|&id, entry| {
        let keep = table.entity(id).is_some_and(|entity| {
            all_placeables
                .get(entity)
                .is_ok_and(|(_, obj, place, ..)| obj.kind == ObjectType::Placeable && Some(place.area) == hero_area)
        });
        if keep {
            return true;
        }
        if let AddedPlaceable::Prop { prop, .. } = entry {
            ground.apply_shapes_mask(*prop, Shapes::Off, 0);
        }
        false
    });

    let data = InstallData::new(&install.0, None);
    let mut process = |(id, object, place, model, activity, placeable): PlaceableRow<'_>| {
        if object.kind != ObjectType::Placeable {
            return;
        }
        let appearance = model.appearance;
        if Some(place.area) != hero_area || appearance <= 0 {
            return;
        }
        let Some(activity) = activity else { return };
        // A bag whose corpse has decayed has a model now: its shapes are asked for again, once per instance (not gated
        // on the shared `physics` model cache, which is already populated after the first decayed corpse).
        let corpse = placeable.filter(|placeable| {
            let bag = &placeable.container;
            bag.is_body_bag == 0 && bag.body_bag_appearance != 0
        });
        let corpse = if let Some(placeable) = corpse {
            corpse_names
                .entry(placeable.container.body_bag_appearance)
                .or_insert_with(|| crate::world::level::drawing::corpse_model_of(&install.0, Some(placeable)))
                .as_deref()
        } else {
            None
        };
        let model_key = corpse.unwrap_or_default();
        let entry = match added.entry(id.0) {
            Entry::Occupied(found)
                if matches!(found.get(), AddedPlaceable::Empty { corpse_tried: false }) && corpse.is_some() =>
            {
                found.remove();
                added.entry(id.0)
            }
            entry => entry,
        };
        let shapes = shapes_for_placeable(activity, placeable, model, &data, &install.0);
        let position = place.position.to_array();
        // Full 3-D model orientation (`CCPlaceable::OnModelReady` 0x00751FB0) so tipped props
        // (such as Redcliffe's overturned barricades) collide in their posed orientation.
        let q = place.saved_rotation(object, placeable).glam();
        let turn = if q.length_squared() > 1e-12 {
            q.normalize()
        } else {
            Quat::IDENTITY
        }
        .to_array();
        // Where its state's animation puts a kinematic shape (a door's leaf, a secret doorway's sliding wall) is
        // `kinematic_shapes`' to follow.
        let vacant = match entry {
            Entry::Occupied(mut found) => {
                if let AddedPlaceable::Prop {
                    prop,
                    shapes: was,
                    position: was_pos,
                    turn: was_turn,
                } = found.get_mut()
                {
                    if *was != shapes {
                        let groups_mask = physics
                            .get(&appearance)
                            .and_then(|models| models.get(model_key))
                            .and_then(Option::as_ref)
                            .map_or(0, |m| m.groups_mask);
                        ground.apply_shapes_mask(*prop, shapes, groups_mask);
                        *was = shapes;
                    }
                    if *was_pos != position || *was_turn != turn {
                        ground.set_prop_pose(*prop, position, turn);
                        *was_pos = position;
                        *was_turn = turn;
                    }
                }
                return;
            }
            Entry::Vacant(vacant) => vacant,
        };
        // The model: the appearance's, or a decayed corpse's bag's, which the appearance leaves empty
        // (`level::corpse_model_of`, 0x0074CB80): its Items box (plc_corpsehmn_01_0, 0x81000001) is the bag's.
        let parsed = physics
            .entry(appearance)
            .or_default()
            .entry_ref(model_key)
            .or_insert_with(|| {
                let model_name = match corpse {
                    Some(model) => model.to_ascii_lowercase(),
                    None => install
                        .0
                        .table_cell("placeable_types.gda", appearance, "ModelName")
                        .ok()?
                        .text()?
                        .to_ascii_lowercase(),
                };
                (!model_name.is_empty())
                    .then(|| super::model_shapes(&install.0, &model_name))
                    .flatten()
                    .map(|(phy, mmh)| ParsedModel::parse(phy, mmh, corpse.is_some()))
            });
        let Some(parsed) = parsed else {
            // No shapes: it never blocks (dev/COLLISION.md section 2). Not asked again unless a body bag decays.
            vacant.insert(AddedPlaceable::Empty {
                corpse_tried: corpse.is_some(),
            });
            return;
        };
        let blocks_sight = super::blocks_sight(&install.0, appearance);
        match ground.add_placeable_parsed(id.0, parsed, position, turn, shapes.in_scene(), blocks_sight) {
            Some(prop) => {
                ground.apply_shapes_mask(prop, shapes, parsed.groups_mask);
                vacant.insert(AddedPlaceable::Prop {
                    prop,
                    shapes,
                    position,
                    turn,
                });
            }
            None => {
                vacant.insert(AddedPlaceable::Empty {
                    corpse_tried: corpse.is_some(),
                });
            }
        }
    };

    if full_pass {
        for row in &all_placeables {
            process(row);
        }
    } else {
        for entity in &changed_placeables {
            if let Ok(row) = all_placeables.get(entity) {
                process(row);
            }
        }
    }
}

fn shapes_for_placeable(
    activity: &Activity,
    placeable: Option<&Placeable>,
    model: &ModelState,
    data: &InstallData<'_>,
    install: &Index,
) -> Shapes {
    let base_type = placeable
        .and_then(|p| p.base_type)
        .unwrap_or_else(|| paragon_core::tables::placeable_types::base_type(data, model.appearance))
        & 0xFF;
    let door = activity.active && base_type == paragon_core::world::objects::door::DOOR_BASE_TYPE;
    let blocks =
        door && paragon_core::world::objects::door::door_blocks_sight(placeable, Some(activity), Some(model), data);
    paragon_core::world::objects::placeables::placeable_shapes(placeable, activity, door, blocks, || {
        install
            .table_number("placeable_types.gda", model.appearance, "RemoveWhenDead")
            .is_ok_and(|n| n != 0.0)
    })
}

/// A placeable's shapes in the scene as its state has them now (core's
/// [`placeable_shapes`](paragon_core::world::objects::placeables::placeable_shapes)); none for an object with no
/// activity.
#[cfg(test)]
pub(crate) fn shapes_now(
    w: &paragon_core::world::World,
    data: &InstallData<'_>,
    install: &Index,
    id: u32,
    appearance: i32,
) -> Option<Shapes> {
    let activity = w.activity(id)?;
    let model = ModelState {
        appearance,
        ..w.model_state(id).cloned().unwrap_or_default()
    };
    Some(shapes_for_placeable(activity, w.placeable(id), &model, data, install))
}

struct KinematicProp {
    actors: Arc<[KinematicNode]>,
    bindings: HashMap<String, Option<usize>>,
    sent: Vec<Option<(Quat, Vec3)>>,
    moving: Vec<bool>,
}

impl KinematicProp {
    fn new(actors: Arc<[KinematicNode]>) -> Self {
        let len = actors.len();
        Self {
            actors,
            bindings: HashMap::default(),
            sent: vec![None; len],
            moving: vec![false; len],
        }
    }
}

#[derive(Default)]
pub(crate) struct KinematicScratch {
    scene: std::sync::Weak<GroundScene>,
    prop_count: usize,
    owned: HashMap<u32, u32>,
    props: HashMap<u32, KinematicProp>,
    descendants: VecDeque<Entity>,
}

/// Each placeable's kinematic shapes (a `.phy` cobj's `MMHNodeCollisionObjType` 1: a door's leaf, Haven's sliding
/// wall) where their model nodes now are. The engine sets a kinematic actor to its node's world matrix, scale divided
/// out, on every node update (`ObjectNode::UpdateWorldTransform` 0x0055E9D0 -> `PhysicsActor::SetGlobalPose`
/// 0x0081E860), and `Object::UpdateTransforms` (0x00548ED0) runs the node tree as its state's animation moves it
/// (DAOLib dev/COLLISION.md section 2, "A kinematic actor follows its node"; #288). Here the drawn placeable's nodes of
/// those names, posed by its state's clips (doors.rs `placeable_looks`), give their pose in the model (relative to the
/// placeable's own place, as the shim composes it), sent when it moves: an open door's leaf no longer stands across its
/// doorway for the cursor's ray.
pub(crate) fn kinematic_shapes(
    ground: Option<Res<Ground>>,
    time: Option<Res<Time<Virtual>>>,
    placeables: Query<(Entity, &crate::scripting::Draws, &GlobalTransform), With<crate::world::doors::PlaceableRest>>,
    ids: Query<&ObjectId>,
    children: Query<&Children>,
    nodes: Query<(&Name, &GlobalTransform)>,
    mut scratch: Local<KinematicScratch>,
) {
    // The area's one scene, whatever static physics it holds.
    let Some(ground) = &ground else { return };
    let KinematicScratch {
        scene,
        prop_count,
        owned,
        props,
        descendants,
    } = &mut *scratch;
    {
        let Ok(registered) = ground.0.props.lock() else { return };
        let replaced = ground.replaces(scene);
        if replaced {
            props.clear();
        }
        // Props are retained when disabled. A new registration is the only change to the ownership map.
        if replaced || *prop_count != registered.len() {
            *prop_count = registered.len();
            owned.clear();
            owned.extend(registered.iter().map(|(&prop, p)| (p.owner, prop)));
            owned.retain(|_, prop| {
                if props.contains_key(prop) {
                    return true;
                }
                let Some(actors) = &registered[prop].kinematic else {
                    return false;
                };
                props.insert(*prop, KinematicProp::new(Arc::clone(actors)));
                true
            });
        }
    }
    if owned.is_empty() {
        return;
    }
    let dt = time.as_deref().map_or(0.0, Time::delta_secs);
    for (entity, object, place) in &placeables {
        let Some(&prop) = ids.get(object.0).ok().and_then(|id| owned.get(&id.0)) else {
            continue;
        };
        let KinematicProp {
            actors,
            bindings,
            sent,
            moving,
        } = props.get_mut(&prop).expect("registered kinematic prop");
        let from = place.affine().inverse();
        descendants.extend(children.get(entity).into_iter().flat_map(RelationshipTarget::iter));
        while let Some(node) = descendants.pop_front() {
            descendants.extend(children.get(node).into_iter().flat_map(RelationshipTarget::iter));
            let Ok((name, at)) = nodes.get(node) else { continue };
            let Some(actor) = *bindings
                .entry_ref(name.as_str())
                .or_insert_with(|| actor_index(name.as_str(), actors))
            else {
                continue;
            };
            let (_, turn, offset) = (from * at.affine()).to_scale_rotation_translation();
            if sent[actor].is_some_and(|(t, o)| t.dot(turn).abs() > 0.999_999 && o.distance(offset) < 1e-4) {
                if moving[actor] {
                    ground.clear_node_velocity(prop, &actors[actor].key);
                    moving[actor] = false;
                }
                continue;
            }
            let step_dt = if sent[actor].is_some() { dt } else { 0.0 };
            ground.set_node_pose_with_dt(prop, &actors[actor].key, turn, offset, step_dt);
            moving[actor] = step_dt > 0.0;
            sent[actor] = Some((turn, offset));
        }
    }
}

/// The scene key of the kinematic actor a drawn model node named `node` moves: the first of `actors` whose `.phy` name
/// the node's answers to (`PhysicsObject::FindActorByLooseName` 0x008398F0,
/// [`loose_name_match`](paragon_core::physics::physics_actor::loose_name_match)). Both names are the files' own, the
/// `.mmh`'s node and the `.phy`'s, as the exe compares them: the scene's lower-case key is no name to compare (#580: no
/// node with a capital, "DoorLow" among them, was bound by it, and no leaf moved).
fn actor_index(node: &str, actors: &[KinematicNode]) -> Option<usize> {
    actors
        .iter()
        .position(|a| paragon_core::physics::physics_actor::loose_name_match(node, &a.actor))
}

#[cfg(test)]
pub(super) fn bound_actor<'a>(node: &str, actors: &'a [KinematicNode]) -> Option<&'a str> {
    actor_index(node, actors).map(|i| actors[i].key.as_str())
}

/// A model's `.phy` and `.mmh`: the shapes, and the hierarchy whose nodes they hang under (empty where it has none).
pub(crate) fn model_shapes(install: &Index, model: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let phy = install.read(&format!("{model}.phy")).ok()?;
    Some((phy, install.read(&format!("{model}.mmh")).unwrap_or_default()))
}

/// `CCPlaceable::BlocksSight` (0x0067A670) of a placeable of `appearance`: its `placeable_types.BaseType` (the byte
/// +0x638) a door's or 8 ([`paragon_core::game::combat::attack::line_of_sight::placeable_blocks_sight`]).
pub fn blocks_sight(install: &Index, appearance: i32) -> bool {
    paragon_core::game::combat::attack::line_of_sight::placeable_blocks_sight(paragon_data::placeable_types::base_type(
        install, appearance,
    ))
}
