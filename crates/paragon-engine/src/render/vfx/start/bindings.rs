//! Bind emitters to the owner's physics and the actor it follows.
use super::hooks::hook_bones;
use super::markers::MoveMarkers;
use crate::creature::model_parts::PhysicsPart;
use crate::render::vfx::playing::{PartOf, VisualEffect};
use crate::scripting::Draws;
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// A shape an effect's emitters are born on: its node, its place in the node's frame and its numbers.
pub(crate) struct BoundShape {
    pub(crate) node: Entity,
    pub(crate) local: Affine3A,
    pub(crate) shape: paragon_assets::PhysicsShape,
}

/// Attached effects share the hierarchy, but their nodes belong to a different model. In particular
/// a surviving selection ring can precede a redrawn body and has a GOB of its own.
pub(super) type OwnerNames<'w, 's> = Query<'w, 's, &'static Name, Without<PartOf>>;

/// What an effect's start reads to find its owner's shapes and the weapons drawn on it.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct OwnerParts<'w, 's> {
    parts: Query<'w, 's, &'static PhysicsPart>,
    pub(super) names: OwnerNames<'w, 's>,
    pub(super) parents: Query<'w, 's, &'static ChildOf>,
    pub(super) weapons: crate::creature::figure::Figured<'w, 's, &'static crate::world::level::creature_spawn::Weapons>,
    pub(super) weapon_holders: Query<'w, 's, (), With<crate::creature::model_parts::WeaponHolder>>,
    pub(super) markers: Res<'w, MoveMarkers>,
}

/// The shapes the owner's emitters are born on (0x0054DD80 BindEmittersToPhysics, once at the attach): the physics
/// shapes of the owner's parts that allow it. A humanoid's parts are merged into one object, each part's rigid body
/// replacing its bone's (0x00571670), so a later part's shapes under a bone take the place of an earlier part's; a
/// weapon or shield is an object of its own (`item`), with its own list.
fn bind_shapes(
    install: &paragon_assets::Index,
    owner: Entity,
    item: bool,
    children: &Query<&Children>,
    physics: &OwnerParts,
) -> Vec<BoundShape> {
    // A placeable carries its one part directly. A figure carries its parts under its body.
    let mut parts: Vec<&PhysicsPart> = std::iter::once(owner)
        .chain(children.iter_descendants(owner))
        .filter_map(|e| physics.parts.get(e).ok())
        .filter(|p| p.item == item)
        .collect();
    parts.sort_by_key(|p| p.order);
    let mut by_node: HashMap<String, Vec<BoundShape>> = HashMap::new();
    let mut nodes = HashMap::new();
    for part in parts {
        let Ok(bytes) = install.read(&format!("{}.phy", part.model.to_ascii_lowercase())) else {
            continue;
        };
        let shapes = paragon_assets::physics_shapes(&bytes);
        if shapes.is_empty() {
            continue;
        }
        nodes.clear();
        for e in children.iter_descendants(part.scope) {
            if let Ok(name) = physics.names.get(e) {
                nodes.entry(name.as_str().to_ascii_lowercase()).or_insert(e);
            }
        }
        let mut own: HashMap<String, Vec<BoundShape>> = HashMap::new();
        for shape in shapes {
            let key = shape.node.to_ascii_lowercase();
            let Some(&node) = nodes.get(&key) else { continue };
            let list = own.entry(key).or_default();
            // Any shape whose allow-emitter-spawn flag is set is bound, whatever its kind (BindToPhysicsShapes,
            // 0x00542166).
            if shape.allow_emitter_spawn {
                let q = shape.rotation;
                let local = Affine3A::from_rotation_translation(
                    Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize(),
                    Vec3::from_array(shape.position),
                );
                list.push(BoundShape { node, local, shape });
            }
        }
        by_node.extend(own);
    }
    by_node.into_values().flatten().collect()
}

/// The attachment type bound to the actor the owner follows (`CMP dword ptr [ESI], 0x4` at 0x00548BD6).
pub(crate) const FOLLOWED_ACTOR_ATTACHMENT: u32 = 4;

/// `Object::BindEmittersToFollowedActorShapes` (0x00548A70): the shapes a non-crust effect's type-4 emitters are born
/// on. An effect with a crust map binds none here (0x00548A95; its type-4 emitters are the crust route's,
/// [`hook_bones`]). Else the effect follows its owner (its first dependency's target object, +4 as `AttachToObjectNode`
/// 0x0054D915 compares it, 0x00548AC8), and the owner's first attach dependency with a node (slot 0x18, true for an
/// `ObjectAttachDependency`, 0x00548B32; the node at +8, 0x00548B3C, the one `Dependency::SetTarget` 0x00568C5D found
/// by name) is Bevy's hierarchy: the node is the owner's parent (`parent`), on the object it follows (the nearest
/// ancestor that `is_object`). The actor bound is that of the node's parent (+0x170, written by `ObjectNode::AddChild`
/// 0x0055F074; read at 0x00548B49, its `ObjectNode::GetPhysicsActor` 0x0053CBF0 called at 0x00548B60), so the shapes
/// are those of the followed object's own parts (`bind`, [`bind_shapes`]) that the bone carries (`name`, compared
/// without case) and that allow emitter spawn (`BindToPhysicsShapes` 0x00542166); a weapon in hand is born over its
/// hand's bone. Every type-4 emitter of the effect binds them (0x00548BD6); an owner attached to nothing (the level's
/// own objects) binds none, and none bound is the exe's false (a node with no parent, or a parent with no actor:
/// 0x00548B55, and `BindToPhysicsShapes` binds nothing to no actor, 0x00542104).
///
/// Left to the caller's loop (`BindEmittersToPhysics` 0x0054DF0C calls this once for each type-4 attachment of an
/// emitter not yet bound, and each call appends, 0x00548BEC): an emitter here has one attachment and binds each shape
/// once. The arrays' default slots (0x00548B24, 0x00548BAF) and the null object (0x00548A7B) are the exe's own guards:
/// slices and an effect that exists have neither.
pub(crate) fn bind_emitters_to_followed_actor_shapes(
    crust: bool,
    items: &[paragon_assets::EffectItem],
    owner: Entity,
    parent: impl Fn(Entity) -> Option<Entity>,
    is_object: impl Fn(Entity) -> bool,
    name: impl Fn(Entity) -> Option<String>,
    bind: impl FnOnce(Entity) -> Vec<BoundShape>,
) -> Vec<BoundShape> {
    let type4 = items.iter().any(is_followed_actor_emitter);
    if crust || !type4 {
        return Vec::new();
    }
    let Some(node) = parent(owner) else {
        return Vec::new();
    };
    let Some(bone) = parent(node) else {
        return Vec::new();
    };
    let followed = std::iter::successors(Some(bone), |&e| parent(e)).find(|&e| is_object(e));
    let (Some(followed), Some(bone)) = (followed, name(bone)) else {
        return Vec::new();
    };
    bind(followed)
        .into_iter()
        .filter(|b| b.shape.allow_emitter_spawn && b.shape.node.eq_ignore_ascii_case(&bone))
        .collect()
}

pub(super) fn bind_emitter_attachments(
    effect: &mut VisualEffect,
    install: &paragon_assets::Index,
    owner_hooks: &[(u8, Entity)],
    is_item: bool,
    children: &Query<&Children>,
    objects: &Query<(), With<Draws>>,
    physics: &OwnerParts,
) {
    if !effect
        .asset
        .effect
        .items
        .iter()
        .any(|i| i.emitter.as_ref().is_some_and(|e| e.attachment.is_some()))
    {
        return;
    }
    let owner = effect.owner;
    let crust = effect.asset.row.crust;
    effect.shapes = bind_shapes(install, owner, is_item, children, physics);
    effect.bones = hook_bones(&effect.asset, owner_hooks, &physics.parents, &physics.names);
    effect.followed = super::bind_emitters_to_followed_actor_shapes(
        crust,
        &effect.asset.effect.items,
        owner,
        |e| physics.parents.get(e).ok().map(ChildOf::parent),
        |e| objects.contains(e),
        |e| physics.names.get(e).ok().map(|n| n.as_str().to_owned()),
        |followed| bind_shapes(install, followed, false, children, physics),
    );
}

/// Whether the emitter binds to the actor followed by its owner (attachment type 4).
pub(super) fn is_followed_actor_emitter(item: &paragon_assets::EffectItem) -> bool {
    item.emitter
        .as_ref()
        .is_some_and(|e| e.attachment.is_some_and(|a| a.kind == super::FOLLOWED_ACTOR_ATTACHMENT))
}

/// Loot Shimmer (1147) emits on the owner's shapes. Both pieces of the installed iron chest
/// allow emitter spawn, and the lid must keep following its own animated node.
#[test]
fn placeable_emitter_binds_the_chest_body_and_lid() {
    use crate::world::doors::PlaceableRest;
    use crate::world::level::drawing::placeable_parts;

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let model = crate::world::area::placeable_model(&install, "genip_chest_iron").unwrap();
    let bytes = install.read(&format!("{}.mmh", model.to_ascii_lowercase())).unwrap();
    let mut world = World::new();
    world.init_resource::<MoveMarkers>();
    let owner = world.spawn_empty().id();
    world
        .entity_mut(owner)
        .insert(placeable_parts(owner, &model, PlaceableRest(HashMap::new())));
    for node in paragon_assets::Model::parse(&bytes).unwrap().nodes() {
        world.spawn((Name::new(node.name), ChildOf(owner)));
    }
    let mut state = bevy::ecs::system::SystemState::<(Query<&Children>, OwnerParts)>::new(&mut world);
    let (children, physics) = state.get_mut(&mut world).unwrap();
    let shapes = bind_shapes(&install, owner, false, &children, &physics);
    let mut nodes: Vec<_> = shapes
        .iter()
        .map(|s| physics.names.get(s.node).unwrap().as_str().to_ascii_lowercase())
        .collect();
    nodes.sort();
    assert_eq!(nodes, ["body", "lid"]);
    assert!(bind_shapes(&install, owner, true, &children, &physics).is_empty());
}
