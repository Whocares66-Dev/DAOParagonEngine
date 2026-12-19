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

/// A binding rule's type (`EmitterPhysicsBindRule::type`, an `emat`'s kind): every shape of the owner's physics
/// nodes (`CMP EAX, 0x1` at 0x0054DEE2).
const EVERY_SHAPE_RULE: u32 = 1;
/// The shapes of the physics node of the rule's name (`CMP EAX, 0x2` at 0x0054DEEA).
const NODE_RULE: u32 = 2;
/// The shapes of each physics node that has a shape of the rule's name (`CMP EAX, 0x3` at 0x0054DEF2).
const SHAPE_RULE: u32 = 3;

impl BoundShape {
    /// `Object::BindEmittersToPhysics` (0x0054DD80), one emitter's rules (0x0054DE90 to 0x0054E012): the shapes of
    /// `owner` (the owner's physics nodes' shapes that allow emitter spawn, node by node: [`bind_shapes`]) the
    /// emitter of `item` is born on, in the order they are bound. An emitter that is no physics-object spawn emitter
    /// binds none, whatever rules its model keeps (the blueprint's option bit 2, 0x0054DE98). Else each rule, in the
    /// model's order, adds its own (`BindToPhysicsShapes` 0x005420F0 appends, so shapes two rules take are bound
    /// twice): type 1 the shapes of every node (0x0054DF55); type 2 those of the node of the rule's name (0x0054DF7A,
    /// 0x0054DF99); type 3 those of a node once for each of its shapes of the rule's name (0x0054DFE2, 0x0054DFFA);
    /// type 4 none of the owner's (0x0054DF0C binds the followed actor's, [`bind_emitters_to_followed_actor_shapes`],
    /// where the crust's hook bone was not bound before, [`hook_bones`]). The names compare exactly, case and all
    /// (`ECString::operator==` 0x004C0DE0).
    ///
    /// Left: a node's name is the one its shapes name it by (the `.phy`'s, which found the node); a type-3 rule is
    /// matched over the shapes `owner` keeps, where the exe matches every shape of the node's actor (0x0054DFCE), so
    /// a rule naming a shape that does not allow spawn takes nothing here; and each binding's own spawn-on-surface
    /// and normal-velocity flags (the rule's bytes +4 and +5, pushed at 0x0054DF42 to 0x0054DF52), of which core's
    /// emitter keeps one pair for all its shapes.
    pub(crate) fn bind_emitters_to_physics<'a>(
        item: &'a paragon_assets::EffectItem,
        owner: &'a [Self],
    ) -> impl Iterator<Item = &'a Self> {
        item.emitter_attachments
            .iter()
            .filter(|_| item.is_physics_object_spawn_emitter)
            .flat_map(move |rule| {
                owner.chunk_by(|a, b| a.node == b.node).flat_map(move |node| {
                    let times = match rule.kind {
                        EVERY_SHAPE_RULE => 1,
                        NODE_RULE => usize::from(node.first().is_some_and(|s| s.shape.node == rule.name)),
                        SHAPE_RULE => node.iter().filter(|s| s.shape.name == rule.name).count(),
                        _ => 0,
                    };
                    std::iter::repeat_n(node, times).flatten()
                })
            })
    }
}

/// Attached effects share the hierarchy, but their nodes belong to a different model. In particular
/// a surviving selection ring can precede a redrawn body and has a GOB of its own.
pub(super) type OwnerNames<'w, 's> = Query<'w, 's, &'static Name, Without<PartOf>>;

/// What an effect's start reads to find its owner's shapes and the weapons drawn on it.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct OwnerParts<'w, 's> {
    parts: Query<'w, 's, &'static PhysicsPart>,
    pub(crate) names: OwnerNames<'w, 's>,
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

// The attachment type bound to the actor the owner follows (`CMP dword ptr [ESI], 0x4` at 0x00548BD6): the one the
// emitters' simulation tests.
pub(crate) use paragon_core::rendering::emitter::sim::FOLLOWED_ACTOR_ATTACHMENT;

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

pub(crate) fn bind_emitter_attachments(
    effect: &mut VisualEffect,
    install: &paragon_assets::Index,
    owner_hooks: &[(u8, Entity)],
    is_item: bool,
    children: &Query<&Children>,
    objects: &Query<(), With<Draws>>,
    physics: &OwnerParts,
) {
    // Nothing is bound for an effect with no rules (`hasEmitterBindRules`, tested at the head of 0x0054DD80) or none
    // of whose emitters with rules is a physics-object spawn emitter (the option bit at 0x0054DE98).
    if !effect
        .asset
        .effect
        .items
        .iter()
        .any(|i| i.is_physics_object_spawn_emitter && !i.emitter_attachments.is_empty())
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

#[cfg(test)]
mod rule_tests {
    use super::*;
    use paragon_assets::{EffectItem, PhysicsShape, ShapeKind};
    use paragon_formats::effect::Attachment;

    /// The shape `name` of the physics node `node`, which is the entity of index `at`.
    fn shape(at: u32, node: &str, name: &str) -> BoundShape {
        BoundShape {
            node: Entity::from_raw_u32(at).unwrap(),
            local: Affine3A::IDENTITY,
            shape: PhysicsShape {
                name: name.to_owned(),
                node: node.to_owned(),
                kind: ShapeKind::Sphere,
                position: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                dimensions: [0.0; 3],
                radius: 1.0,
                height: 0.0,
                allow_emitter_spawn: true,
                volume: 1.0,
                mask: 0,
            },
        }
    }

    /// An owner of three physics nodes: the chest's two capsules, the head's sphere, and the blade's two boxes named
    /// alike.
    fn owner() -> Vec<BoundShape> {
        vec![
            shape(1, "Chest", "Capsule01"),
            shape(1, "Chest", "Capsule02"),
            shape(2, "Head", "Sphere01"),
            shape(3, "Blade", "Edge"),
            shape(3, "Blade", "Edge"),
        ]
    }

    /// A physics-object spawn emitter (or not, by `spawns`) with the rules `(kind, name)`.
    fn emitter(spawns: bool, rules: &[(u32, &str)]) -> EffectItem {
        EffectItem {
            is_physics_object_spawn_emitter: spawns,
            emitter_attachments: rules
                .iter()
                .map(|&(kind, name)| Attachment {
                    kind,
                    name: name.to_owned(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    /// The names of the shapes the rules bind, in the order bound.
    fn bound(spawns: bool, rules: &[(u32, &str)]) -> Vec<String> {
        let (item, owner) = (emitter(spawns, rules), owner());
        BoundShape::bind_emitters_to_physics(&item, &owner)
            .map(|b| format!("{}/{}", b.shape.node, b.shape.name))
            .collect()
    }

    const ALL: [&str; 5] = [
        "Chest/Capsule01",
        "Chest/Capsule02",
        "Head/Sphere01",
        "Blade/Edge",
        "Blade/Edge",
    ];

    /// 0x0054DF55: a type-1 rule binds the shapes of every physics node.
    #[test]
    fn a_type_1_rule_binds_every_nodes_shapes() {
        assert_eq!(bound(true, &[(1, "")]), ALL);
    }

    /// 0x0054DE98: an emitter that is no physics-object spawn emitter binds nothing, whatever rules its model keeps.
    #[test]
    fn an_emitter_without_the_spawn_option_binds_nothing() {
        assert!(bound(false, &[(1, ""), (2, "Head"), (3, "Edge")]).is_empty());
    }

    /// 0x0054DF7A: a type-2 rule binds the shapes of the node of its name, compared exactly (`ECString::operator==`
    /// 0x004C0DE0): another case names no node.
    #[test]
    fn a_type_2_rule_binds_the_node_of_its_name_exactly() {
        assert_eq!(bound(true, &[(2, "Chest")]), ALL[..2]);
        assert!(bound(true, &[(2, "chest")]).is_empty());
        assert!(bound(true, &[(2, "Capsule01")]).is_empty());
    }

    /// 0x0054DFE2 to 0x0054DFFA: a type-3 rule binds a node's shapes once for each of its shapes of the rule's name,
    /// so the chest's two capsules are both bound for the one named, and the blade's two edges twice over.
    #[test]
    fn a_type_3_rule_binds_a_nodes_shapes_for_each_shape_of_its_name() {
        assert_eq!(bound(true, &[(3, "Capsule02")]), ALL[..2]);
        assert_eq!(bound(true, &[(3, "Edge")]), [ALL[3], ALL[4], ALL[3], ALL[4]]);
        assert!(bound(true, &[(3, "edge")]).is_empty());
        assert!(bound(true, &[(3, "Chest")]).is_empty());
    }

    /// 0x0054DF0C: a type-4 rule takes none of the owner's shapes (the followed actor's are bound for it), and a rule
    /// of no known type binds nothing.
    #[test]
    fn a_type_4_rule_takes_none_of_the_owners_shapes() {
        assert!(bound(true, &[(FOLLOWED_ACTOR_ATTACHMENT, "")]).is_empty());
        assert!(bound(true, &[(0, ""), (5, "Head")]).is_empty());
    }

    /// `BindToPhysicsShapes` (0x005420F0) appends: every rule of the list adds its shapes in the model's order, a
    /// shape two rules take bound twice.
    #[test]
    fn every_rule_of_the_list_adds_its_shapes_in_order() {
        let rules = [
            (2, "Head"),
            (FOLLOWED_ACTOR_ATTACHMENT, ""),
            (3, "Capsule01"),
            (2, "Head"),
        ];
        assert_eq!(bound(true, &rules), [ALL[2], ALL[0], ALL[1], ALL[2]]);
    }
}
