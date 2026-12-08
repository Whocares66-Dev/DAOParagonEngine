//! Placeable shapes, trigger boxes, and animated kinematic actors.

use super::{Ground, GroundScene};
use crate::scripting::install_data::InstallData;
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::world::objects::placeables::Shapes;
use paragon_data::tables::Tables;
use std::sync::Arc;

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
    /// Its `.phy`'s boxes, each with the trigger twin `CreateTriggerShapes` (0x00820120) would make of it.
    pub(super) boxes: Vec<PropBox>,
    /// The mask `SetGroupsMask` (0x0081E5F0) last wrote over every shape, twins included; none while each keeps its own
    /// ([`paragon_core::world::objects::placeables::Shapes::written_mask`]).
    pub(super) written: Option<u32>,
    /// Whether its shapes are in the scene ([`paragon_core::world::objects::placeables::Shapes::in_scene`]).
    pub(super) on: bool,
    /// Its kinematic actors' nodes ([`KinematicNode`]), which [`kinematic_shapes`] binds the drawn model's nodes to.
    pub(super) kinematic: Vec<super::KinematicNode>,
}

/// A box of a placeable's `.phy` as its actor holds it.
pub(super) struct PropBox {
    /// The model node it hangs under, lower case, where that node's actor is kinematic (a door's leaf) and follows it
    /// ([`Ground::set_node_pose`]).
    pub(super) follows: Option<String>,
    /// Its node's pose in the model: the `.mmh`'s rest pose ([`node_frame`]), or where a kinematic node now is.
    pub(super) node: Affine3A,
    /// Its own pose under its node, the `.phy`'s.
    pub(super) local: Affine3A,
    pub(super) half_extents: Vec3,
    /// Its own groups mask, the `.phy`'s bits0.
    pub(super) own: u32,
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
fn kinematic_nodes_of(phy: &[u8], keys: &[String]) -> Vec<KinematicNode> {
    let shapes = paragon_assets::physics_shapes(phy);
    keys.iter()
        .map(|key| KinematicNode {
            actor: shapes
                .iter()
                .find(|s| s.node.eq_ignore_ascii_case(key))
                .map_or_else(|| key.clone(), |s| s.node.clone()),
            key: key.clone(),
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
        let boxes = prop_boxes(phy, mmh, &keys);
        if let Ok(mut props) = self.0.props.lock() {
            props.insert(
                prop,
                Prop {
                    owner,
                    blocks_sight,
                    placed: Affine3A::from_rotation_translation(Quat::from_array(turn), Vec3::from_array(position)),
                    boxes,
                    written: None,
                    on,
                    kinematic: kinematic_nodes_of(phy, &keys),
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
    pub(crate) fn kinematic_nodes(&self, prop: u32) -> Vec<KinematicNode> {
        self.0
            .props
            .lock()
            .ok()
            .and_then(|props| props.get(&prop).map(|p| p.kinematic.clone()))
            .unwrap_or_default()
    }

    /// A placeable's kinematic shapes under `node` (lower case) put where the node now is in the model
    /// (`Collision::set_prop_node_pose`), its boxes' trigger twins with them: a twin is a shape of its box's actor
    /// (`CreateTriggerShapes` 0x00820120), which `PhysicsActor::SetGlobalPose` (0x0081E860) moves whole.
    pub fn set_node_pose(&self, prop: u32, node: &str, turn: Quat, at: Vec3) {
        if let Ok(mut c) = self.0.collision.write() {
            c.set_prop_node_pose(prop, node, turn.to_array(), at.to_array());
        }
        if let Ok(mut props) = self.0.props.lock()
            && let Some(p) = props.get_mut(&prop)
        {
            let pose = Affine3A::from_rotation_translation(turn, at);
            for b in p.boxes.iter_mut().filter(|b| b.follows.as_deref() == Some(node)) {
                b.node = pose;
            }
        }
    }
}

/// Each placeable's shapes in the scene, a door's switched by its state. All again where the scene is new (an area
/// entered). Read over the rules (the hero's area, the placeables); the scene is written through its own lock.
pub(crate) fn placeable_shapes(
    world: &World,
    install: Res<crate::world::level::Install>,
    ground: Option<Res<Ground>>,
    mut added: Local<HashMap<u32, (u32, Shapes)>>,
    mut models: Local<HashMap<(i32, String), Option<Arc<(Vec<u8>, Vec<u8>)>>>>,
    mut scene: Local<std::sync::Weak<GroundScene>>,
) {
    if !crate::scripting::rules::has_rules(world) {
        return;
    }
    let w = crate::scripting::rules::rules(world);
    // The area's one scene, whatever static physics it holds.
    let Some(ground) = &ground else { return };
    let ground: &Ground = ground;
    if ground.replaces(&mut scene) {
        added.clear();
    }
    let hero_area = w.place(w.hero()).map(|h| h.area);
    // A placeable destroyed takes its shapes with it (#296: the Alienage's gate, removed when dead; a bricked wall
    // DestroyObject takes): its prop out of the scene once the object is gone. INFERRED (#169): the deleting destructor
    // (0x007515B0) and the area's remove (0x00697060) are not read for the physics object's release; that a destroyed
    // object blocks nothing is taken as given.
    added.retain(|&id, (prop, _)| {
        if w.get(id).is_some() {
            return true;
        }
        if *prop != u32::MAX {
            ground.apply_shapes(*prop, Shapes::Off, None);
        }
        false
    });
    let data = InstallData::new(&install.0, None);
    for id in w.ids() {
        let (Some(o), Some(place), Some(appearance)) =
            (w.get(id), w.place(id), w.model_state(id).map(|m| m.appearance))
        else {
            continue;
        };
        if o.kind != paragon_core::world::state::object::ObjectType::Placeable
            || appearance <= 0
            || Some(place.area) != hero_area
        {
            continue;
        }
        // A bag whose corpse has decayed has a model now: its shapes are asked for again, once (a corpse model
        // already tried, with or without a .phy, is not asked again).
        let corpse = crate::world::level::drawing::corpse_model_of(&install.0, w.placeable(id));
        if let Some(model) = &corpse
            && added.get(&id).is_some_and(|a| a.0 == u32::MAX)
            && !models.contains_key(&(appearance, model.clone()))
        {
            added.remove(&id);
        }
        let Some(shapes) = super::shapes_now(w, &data, &install.0, id, appearance) else {
            continue;
        };
        // Where its state's animation puts a kinematic shape (a door's leaf, a secret doorway's sliding wall) is
        // `kinematic_shapes`' to follow.
        match added.get(&id).copied() {
            Some((_, was)) if was == shapes => continue,
            Some((prop, _)) => {
                // The model its shapes were made from, kept since.
                let model = models
                    .get(&(appearance, corpse.unwrap_or_default()))
                    .and_then(|m| m.as_deref());
                ground.apply_shapes(prop, shapes, model);
                added.insert(id, (prop, shapes));
                continue;
            }
            None => {}
        }
        // The model: the appearance's, or a decayed corpse's bag's, which the appearance leaves empty
        // (`level::corpse_model_of`, 0x0074CB80): its Items box (plc_corpsehmn_01_0, 0x81000001) is the bag's.
        let phy = models
            .entry((appearance, corpse.clone().unwrap_or_default()))
            .or_insert_with(|| {
                let model = match corpse {
                    Some(model) => model,
                    None => install
                        .0
                        .table_cell("placeable_types.gda", appearance, "ModelName")
                        .ok()?
                        .text()?
                        .to_owned(),
                }
                .to_ascii_lowercase();
                (!model.is_empty())
                    .then(|| super::model_shapes(&install.0, &model))
                    .flatten()
                    .map(Arc::new)
            })
            .clone();
        let Some(phy) = phy else {
            // No shapes: it never blocks (dev/COLLISION.md section 2). Not asked again.
            added.insert(id, (u32::MAX, Shapes::Own));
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
                ground.apply_shapes(prop, shapes, Some(&phy));
                added.insert(id, (prop, shapes));
            }
            None => _ = added.insert(id, (u32::MAX, Shapes::Own)),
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
    Some(paragon_core::world::objects::placeables::placeable_shapes(
        w.placeable(id),
        activity,
        paragon_core::world::objects::door::is_door(w, Some(data), id),
        paragon_core::world::objects::door::door_blocks(w, Some(data), id),
        || {
            install
                .table_number("placeable_types.gda", appearance, "RemoveWhenDead")
                .is_ok_and(|n| n != 0.0)
        },
    ))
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
    placeables: Query<(Entity, &crate::scripting::Draws, &GlobalTransform), With<crate::world::doors::PlaceableRest>>,
    ids: Query<&paragon_core::world::state::object_table::ObjectId>,
    children: Query<&Children>,
    nodes: Query<(&Name, &GlobalTransform)>,
    mut props: Local<HashMap<u32, Vec<KinematicNode>>>,
    mut sent: Local<HashMap<(u32, String), (Quat, Vec3)>>,
    mut scene: Local<std::sync::Weak<GroundScene>>,
) {
    // The area's one scene, whatever static physics it holds.
    let Some(ground) = &ground else { return };
    let ground: &Ground = ground;
    if ground.replaces(&mut scene) {
        props.clear();
        sent.clear();
    }
    let owned: HashMap<u32, u32> = match ground.0.props.lock() {
        Ok(props) => props.iter().map(|(&prop, p)| (p.owner, prop)).collect(),
        Err(_) => return,
    };
    for (entity, object, place) in &placeables {
        let Some(&prop) = ids.get(object.0).ok().and_then(|id| owned.get(&id.0)) else {
            continue;
        };
        let actors = props.entry(prop).or_insert_with(|| ground.kinematic_nodes(prop));
        if actors.is_empty() {
            continue;
        }
        let from = place.affine().inverse();
        for node in children.iter_descendants(entity) {
            let Ok((name, at)) = nodes.get(node) else { continue };
            let Some(key) = bound_actor(name.as_str(), actors) else {
                continue;
            };
            let (_, turn, offset) = (from * at.affine()).to_scale_rotation_translation();
            let entry = (prop, key.to_owned());
            if sent
                .get(&entry)
                .is_some_and(|(t, o)| t.dot(turn).abs() > 0.999_999 && o.distance(offset) < 1e-4)
            {
                continue;
            }
            ground.set_node_pose(prop, key, turn, offset);
            sent.insert(entry, (turn, offset));
        }
    }
}

/// The scene key of the kinematic actor a drawn model node named `node` moves: the first of `actors` whose `.phy` name
/// the node's answers to (`PhysicsObject::FindActorByLooseName` 0x008398F0,
/// [`loose_name_match`](paragon_core::physics::physics_actor::loose_name_match)). Both names are the files' own, the
/// `.mmh`'s node and the `.phy`'s, as the exe compares them: the scene's lower-case key is no name to compare (#580: no
/// node with a capital, "DoorLow" among them, was bound by it, and no leaf moved).
pub(super) fn bound_actor<'a>(node: &str, actors: &'a [KinematicNode]) -> Option<&'a str> {
    actors
        .iter()
        .find(|a| paragon_core::physics::physics_actor::loose_name_match(node, &a.actor))
        .map(|a| a.key.as_str())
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

/// A placeable's boxes as its actors hold them ([`PropBox`]): each box shape of its `.phy`
/// (`paragon_assets::physics_shapes`), in the frame of the `.mmh` node of its name ([`node_frame`]; none without the
/// model), following that node where its actor is kinematic (`kinematic`, the collision scene's `prop_nodes`: a cobj of
/// `MMHNodeCollisionObjType` 1), as the collision scene's `add_prop` takes the same shapes.
fn prop_boxes(phy: &[u8], mmh: &[u8], kinematic: &[String]) -> Vec<PropBox> {
    let model = if mmh.is_empty() {
        None
    } else {
        paragon_formats::model::read(mmh).ok()
    };
    paragon_assets::physics_shapes(phy)
        .into_iter()
        .filter(|s| s.kind == paragon_assets::ShapeKind::Box)
        .map(|s| {
            let lower = s.node.to_ascii_lowercase();
            PropBox {
                follows: (model.is_some() && kinematic.contains(&lower)).then_some(lower),
                node: model.as_ref().map_or(Affine3A::IDENTITY, |m| node_frame(m, &s.node)),
                local: Affine3A::from_rotation_translation(Quat::from_array(s.rotation), Vec3::from_array(s.position)),
                half_extents: Vec3::from_array(s.dimensions),
                own: s.mask,
            }
        })
        .collect()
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
