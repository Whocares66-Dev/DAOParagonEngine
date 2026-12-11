//! Placeable shapes, trigger boxes, and animated kinematic actors.

use super::{Ground, GroundScene};
use crate::scripting::install_data::InstallData;
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::platform::collections::hash_map::Entry;
use bevy::prelude::*;
use paragon_assets::{Index, PhysicsShape};
use paragon_core::world::ActiveHero;
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::objects::placeables::Shapes;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::Tables;
use std::collections::VecDeque;
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// A placeable in the scene: the script object it belongs to, whether it blocks sight (`CCPlaceable::BlocksSight`:
/// placeable base type 1 or 8), and what its physics object holds that the trigger report asks
/// ([`Ground::box_overlaps`]): its boxes, the groups mask last written over its shapes and whether its shapes are in
/// the scene. The scene's own queries hold the same state in the collision scene, written together
/// ([`Ground::apply_shapes`]).
pub(super) struct Prop {
    pub(super) owner: u32,
    pub(super) blocks_sight: bool,
    /// Where it is placed: its place, turned by its facing.
    pub(super) placed: Affine3A,
    /// Its `.phy`'s shapes (boxes, spheres, capsules, and meshes), each posed under its node; box shapes also carry
    /// their box index for trigger twins (`CreateTriggerShapes` 0x00820120).
    pub(super) shapes: Vec<PropShape>,
    /// The mask `SetGroupsMask` (0x0081E5F0) last wrote over every shape, twins included; none while each keeps its own
    /// ([`paragon_core::world::objects::placeables::Shapes::written_mask`]).
    pub(super) written: Option<u32>,
    /// Whether its shapes are in the scene ([`paragon_core::world::objects::placeables::Shapes::in_scene`]).
    pub(super) on: bool,
    /// Its kinematic actors' nodes ([`KinematicNode`]), which [`kinematic_shapes`] binds the drawn model's nodes to.
    kinematic: Option<Arc<[KinematicNode]>>,
}

/// Geometry of a placeable's `.phy` shape.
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
    /// Its node's pose in the model: the `.mmh`'s rest pose ([`node_frame`]), or where a kinematic node now is.
    pub(super) node: Affine3A,
    /// Its own pose under its node, the `.phy`'s (with a capsule stood up along its local Y axis).
    pub(super) local: Affine3A,
    pub(super) kind: PropShapeKind,
    /// Its own groups mask, the `.phy`'s bits0.
    pub(super) own: u32,
    /// Current world-space linear velocity (m/s) of this shape's actor; zero for static or resting placeables.
    pub(super) velocity: Vec3,
}

/// A node a placeable's kinematic shapes hang under: its name as the `.phy` gives it, the actor's name
/// `PhysicsObject::FindActorByLooseName` (0x008398F0) compares a model node's with, and the collision scene's key for
/// it, lower case (`Collision::prop_nodes`, [`Ground::set_node_pose`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KinematicNode {
    pub(crate) actor: String,
    pub(crate) key: String,
}

/// The kinematic nodes of a placeable's `.phy` for the collision scene's keys `keys` (lower case): each key with the
/// node name the file gives the shapes under it, the first of the file's order; a key no shape's node gives is its own
/// name.
fn kinematic_nodes_of(shapes: &[PhysicsShape], keys: Vec<String>) -> Arc<[KinematicNode]> {
    keys.into_iter()
        .map(|key| KinematicNode {
            actor: shapes
                .iter()
                .find(|s| s.node.eq_ignore_ascii_case(&key))
                .map_or_else(|| key.clone(), |s| s.node.clone()),
            key,
        })
        .collect()
}

impl Ground {
    /// A placeable's shapes in the scene, turned `turn` about its place, on or off, each keeping its own mask; its
    /// owner (the script object `owner`), whether it blocks sight and its boxes ([`prop_boxes`]) are kept for the rays'
    /// owners and the trigger report. The prop's number, none for no shapes.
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
        let shapes = paragon_assets::physics_shapes(phy);
        let prop_shapes = prop_shapes(phy, mmh, &keys);
        if let Ok(mut props) = self.0.props.lock() {
            props.insert(
                prop,
                Prop {
                    owner,
                    blocks_sight,
                    placed: Affine3A::from_rotation_translation(Quat::from_array(turn), Vec3::from_array(position)),
                    shapes: prop_shapes,
                    written: None,
                    on,
                    kinematic: (!keys.is_empty()).then(|| kinematic_nodes_of(&shapes, keys)),
                },
            );
        }
        Some(prop)
    }

    /// Puts a placeable's shapes in the scene as `shapes` says (`CCPlaceable::SetCollisionBlocking` 0x0074D350 and a
    /// placeable's activity, [`Shapes::in_scene`] and [`Shapes::written_mask`]), in the collision scene and in what the
    /// trigger report asks alike; `model` is its `.phy` and `.mmh`, whose physics object's groups mask a blocking
    /// door's shapes get ([`paragon_assets::physics_object_get_groups_mask`]).
    pub fn apply_shapes(&self, prop: u32, shapes: Shapes, model: Option<&(Vec<u8>, Vec<u8>)>) {
        let written = shapes
            .written_mask(|| model.map_or(0, |(phy, mmh)| paragon_assets::physics_object_get_groups_mask(phy, mmh)));
        if let Ok(mut c) = self.0.collision.write() {
            c.set_prop_enabled(prop, shapes.in_scene());
            // The collision scene's 0 is "each shape its own".
            c.set_prop_mask(prop, written.unwrap_or(0));
        }
        if let Ok(mut props) = self.0.props.lock()
            && let Some(p) = props.get_mut(&prop)
        {
            p.on = shapes.in_scene();
            p.written = written;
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
            let pose = Affine3A::from_rotation_translation(turn, at);
            let placed = p.placed;
            for s in p.shapes.iter_mut().filter(|s| s.follows.as_deref() == Some(node)) {
                let old_world = Vec3::from((placed * s.node * s.local).translation);
                s.node = pose;
                let new_world = Vec3::from((placed * s.node * s.local).translation);
                s.velocity = if dt > 0.0 {
                    (new_world - old_world) / dt
                } else {
                    Vec3::ZERO
                };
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
                PropShape {
                    follows: s.follows,
                    node: Affine3A::IDENTITY,
                    local: Affine3A::from_translation(Vec3::from_array(s.local_position)),
                    kind,
                    own: s.mask,
                    velocity: Vec3::from_array(s.velocity),
                }
            })
            .collect();
        props.insert(
            id,
            Prop {
                owner,
                blocks_sight: false,
                placed: Affine3A::from_translation(Vec3::from_array(position)),
                shapes: built,
                written: None,
                on: true,
                kinematic: None,
            },
        );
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

type PhysicsModels = HashMap<i32, HashMap<String, Option<(Vec<u8>, Vec<u8>)>>>;

#[derive(Default)]
pub(crate) struct PlaceableModels {
    physics: PhysicsModels,
    corpse_names: HashMap<i32, Option<String>>,
}

pub(crate) enum AddedPlaceable {
    Empty { corpse_tried: bool },
    Prop { prop: u32, shapes: Shapes },
}

/// Each placeable's shapes in the scene, a door's switched by its state. All again where the scene is new (an area
/// entered). Read over the rules (the hero's area, the placeables); the scene is written through its own lock.
pub(crate) fn placeable_shapes(
    world: &World,
    hero: Option<Res<ActiveHero>>,
    table: Option<Res<Objects>>,
    objects: Query<&Object>,
    places: Query<&Place>,
    placeables: Query<(&ModelState, Option<&Placeable>)>,
    install: Res<crate::world::level::Install>,
    ground: Option<Res<Ground>>,
    mut added: Local<HashMap<u32, AddedPlaceable>>,
    mut models: Local<PlaceableModels>,
    mut scene: Local<std::sync::Weak<GroundScene>>,
) {
    if install.is_changed() {
        models.corpse_names.clear();
    }
    let (Some(hero), Some(table), Some(ground)) = (hero, table, ground.as_deref()) else {
        return;
    };
    if ground.replaces(&mut scene) {
        added.clear();
    }
    let PlaceableModels { physics, corpse_names } = &mut *models;
    let hero_area = table
        .entity(hero.0)
        .and_then(|entity| places.get(entity).ok())
        .map(|place| place.area);
    // A placeable destroyed takes its shapes with it (#296: the Alienage's gate, removed when dead; a bricked wall
    // DestroyObject takes): its prop out of the scene once the object is gone. INFERRED (#169): the deleting destructor
    // (0x007515B0) and the area's remove (0x00697060) are not read for the physics object's release; that a destroyed
    // object blocks nothing is taken as given.
    added.retain(|&id, state| {
        if table.entity(id).is_some_and(|entity| objects.get(entity).is_ok()) {
            return true;
        }
        if let AddedPlaceable::Prop { prop, .. } = state {
            ground.apply_shapes(*prop, Shapes::Off, None);
        }
        false
    });
    let data = InstallData::new(&install.0, None);
    let script = paragon_core::world::World::from_ecs(world);
    for (id, entity) in table.iter() {
        if !objects
            .get(entity)
            .is_ok_and(|object| object.kind == ObjectType::Placeable)
        {
            continue;
        }
        let Ok(place) = places.get(entity) else { continue };
        let Ok((model, placeable)) = placeables.get(entity) else {
            continue;
        };
        let appearance = model.appearance;
        if Some(place.area) != hero_area || appearance <= 0 {
            continue;
        }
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
        let entry = match added.entry(id) {
            Entry::Occupied(found)
                if matches!(found.get(), AddedPlaceable::Empty { corpse_tried: false }) && corpse.is_some() =>
            {
                found.remove();
                added.entry(id)
            }
            entry => entry,
        };
        let Some(shapes) = super::shapes_now(script, &data, &install.0, id, appearance) else {
            continue;
        };
        // Where its state's animation puts a kinematic shape (a door's leaf, a secret doorway's sliding wall) is
        // `kinematic_shapes`' to follow.
        let vacant = match entry {
            Entry::Occupied(mut found) => {
                if let AddedPlaceable::Prop { prop, shapes: was } = found.get_mut()
                    && *was != shapes
                {
                    // The model its shapes were made from, kept since.
                    let model = physics
                        .get(&appearance)
                        .and_then(|models| models.get(model_key))
                        .and_then(Option::as_ref);
                    ground.apply_shapes(*prop, shapes, model);
                    *was = shapes;
                }
                continue;
            }
            Entry::Vacant(vacant) => vacant,
        };
        // The model: the appearance's, or a decayed corpse's bag's, which the appearance leaves empty
        // (`level::corpse_model_of`, 0x0074CB80): its Items box (plc_corpsehmn_01_0, 0x81000001) is the bag's.
        let phy = physics
            .entry(appearance)
            .or_default()
            .entry_ref(model_key)
            .or_insert_with(|| {
                let model = match corpse {
                    Some(model) => model.to_ascii_lowercase(),
                    None => install
                        .0
                        .table_cell("placeable_types.gda", appearance, "ModelName")
                        .ok()?
                        .text()?
                        .to_ascii_lowercase(),
                };
                (!model.is_empty())
                    .then(|| super::model_shapes(&install.0, &model))
                    .flatten()
            });
        let Some(phy) = phy else {
            // No shapes: it never blocks (dev/COLLISION.md section 2). Not asked again unless a body bag decays.
            vacant.insert(AddedPlaceable::Empty {
                corpse_tried: corpse.is_some(),
            });
            continue;
        };
        // Its facing about z, as GetFacing has it (0 along +y).
        let turn = Quat::from_rotation_z(place.facing().to_radians()).to_array();
        let blocks_sight = super::blocks_sight(&install.0, appearance);
        match ground.add_placeable(
            id,
            &phy.0,
            &phy.1,
            place.position.to_array(),
            turn,
            shapes.in_scene(),
            blocks_sight,
        ) {
            Some(prop) => {
                ground.apply_shapes(prop, shapes, Some(phy));
                vacant.insert(AddedPlaceable::Prop { prop, shapes });
            }
            None => {
                vacant.insert(AddedPlaceable::Empty {
                    corpse_tried: corpse.is_some(),
                });
            }
        }
    }
}

/// A placeable's shapes in the scene as its state has them now (core's
/// [`placeable_shapes`](paragon_core::world::objects::placeables::placeable_shapes)); none for an object with no
/// activity.
///
/// A door's shapes follow `DoorBlocks` (0x0074BCC0: active, +0x2C5, and its state's BlockVis), which 0x0074E850
/// hands to `SetCollisionBlocking` (0x0074D350) for a door alone (+0x638 == 1); any other placeable keeps its `.phy`
/// mask in every state (DAOLib dev/PLACEABLES.md, 4add0c9; dev/COLLISION.md section 2). Whether it is a door is core's
/// one door test with the tables, as `UpdateDoorCollision` (0x0074E850) and the trigger report (0x007E979A) ask it:
/// the byte the host read at the template's load, else `placeable_types`' (`GetPlaceableBaseType` 0x0065EFC0); asked
/// without the tables, a door whose byte was not given kept its `.phy` mask open or shut, and its leaf held the walk at
/// its doorway (#580).
///
/// An inactive placeable of any kind is out of the walkers' way: seen in vanilla (#242, Eluvian, Ostagar's
/// pre100ip_tower_gate_closed, BaseType 5: the hero walks through it inactive, both from a save and after
/// SetObjectActive(FALSE) at run time, and stops at it active). Nothing on SetActive's path read so far (0x0074F200,
/// 0x00698CD0, 0x0069A950, 0x00696F50, 0x00695A90) touches the physics object, so how the shapes leave is inferred
/// (#169); the 0.5 s fade is not kept. A dead one, no door, of a type removed when dead has Items alone
/// (`SetCurrentHealth` 0x0074E8E0's `SetCollisionBlocking(0)`).
pub(crate) fn shapes_now(
    w: &paragon_core::world::World,
    data: &InstallData<'_>,
    install: &Index,
    id: u32,
    appearance: i32,
) -> Option<Shapes> {
    let activity = w.activity(id)?;
    let door = activity.active && paragon_core::world::objects::door::is_door(w, data, id);
    Some(paragon_core::world::objects::placeables::placeable_shapes(
        w.placeable(id),
        activity,
        door,
        door && paragon_core::world::objects::door::door_blocks(w, data, id),
        || {
            install
                .table_number("placeable_types.gda", appearance, "RemoveWhenDead")
                .is_ok_and(|n| n != 0.0)
        },
    ))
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
    time: Option<Res<Time>>,
    placeables: Query<(Entity, &crate::scripting::Draws, &GlobalTransform), With<crate::world::doors::PlaceableRest>>,
    ids: Query<&paragon_core::world::state::object_table::ObjectId>,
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

/// A placeable's shapes as its actors hold them ([`PropShape`]): boxes, spheres, capsules, and triangle meshes of
/// its `.phy`, each in the frame of the `.mmh` node of its name ([`node_frame`]; none without the model), following
/// that node where its actor is kinematic (`kinematic`, the collision scene's `prop_nodes`: a cobj of
/// `MMHNodeCollisionObjType` 1).
fn prop_shapes(phy: &[u8], mmh: &[u8], kinematic: &[String]) -> Vec<PropShape> {
    use paragon_formats::collision::{Kind, shapes_of};
    let Ok(file) = paragon_formats::gff4::File::parse(phy) else {
        return Vec::new();
    };
    let model = if mmh.is_empty() {
        None
    } else {
        paragon_formats::model::read(mmh).ok()
    };
    let mut box_index = 0u32;
    let mut out = Vec::new();
    for s in shapes_of(&file) {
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
        let mut local = Affine3A::from_rotation_translation(Quat::from_array(s.rotation), Vec3::from_array(s.position));
        if s.kind == Kind::Capsule {
            const HALF_ROOT_2: f32 = std::f32::consts::FRAC_1_SQRT_2;
            local *= Affine3A::from_rotation_translation(
                Quat::from_xyzw(-HALF_ROOT_2, 0.0, 0.0, HALF_ROOT_2),
                Vec3::new(0.0, 0.0, s.radius + s.height * 0.5),
            );
        }
        out.push(PropShape {
            follows: model
                .as_ref()
                .and_then(|_| kinematic.iter().find(|key| key.eq_ignore_ascii_case(&s.node)))
                .cloned(),
            node: model.as_ref().map_or(Affine3A::IDENTITY, |m| node_frame(m, &s.node)),
            local,
            kind,
            own: s.mask,
            velocity: Vec3::ZERO,
        });
    }
    out
}

/// A model node's rest pose in its model: the first node of the name in the file's order, its parents' rotations and
/// translations composed from the top down, unscaled, as the engine poses its actor (DAOLib's `ShapesOf` with the
/// model, dev/COLLISION.md section 2); none for a name the model lacks.
pub(super) fn node_frame(model: &paragon_formats::model::Hierarchy, name: &str) -> Affine3A {
    let Some(mut at) = model.nodes.iter().position(|n| n.name == name) else {
        return Affine3A::IDENTITY;
    };
    let mut frame = Affine3A::IDENTITY;
    // A node's parent comes before it; the count bounds a file that says otherwise.
    for _ in 0..model.nodes.len() {
        let node = &model.nodes[at];
        frame =
            Affine3A::from_rotation_translation(Quat::from_array(node.rotation), Vec3::from_array(node.translation))
                * frame;
        match node.parent {
            Some(parent) if parent < model.nodes.len() => at = parent,
            _ => break,
        }
    }
    frame
}
