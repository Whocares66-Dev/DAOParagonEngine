//! Effect entity ownership and synchronization with its owner.

use super::{PartOf, VisualEffect};
use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;

/// The node of an item's `copy`th copy (the first, `nodes`, is every item's; a crust hook's others are `extra`). An
/// item with no such copy gives its first.
pub(crate) fn node_of(nodes: &[Entity], extra: &[(usize, usize, Entity)], item: usize, copy: usize) -> Option<Entity> {
    // Placement appends these in (item, copy) order.
    if copy > 0
        && let Ok(at) = extra.binary_search_by_key(&(item, copy), |&(i, c, _)| (i, c))
    {
        return Some(extra[at].2);
    }
    nodes.get(item).copied()
}

/// Spawns an effect with `extra` on its entity, and makes the entities it already holds its [`PartOf`]. (The emitters'
/// mesh particles join it as they are made.)
pub(crate) fn spawn_visual(commands: &mut Commands, extra: impl Bundle, effect: VisualEffect) -> Entity {
    let entity = commands.spawn_empty().id();
    for part in effect
        .nodes
        .iter()
        .chain([&effect.root])
        .copied()
        .chain(effect.extra_nodes.iter().map(|n| n.2))
        .chain(effect.emitters.iter().map(|e| e.mesh_entity))
        .chain(
            effect
                .emitters
                .iter()
                .filter_map(|e| e.splat_mesh.as_ref().map(|s| s.0)),
        )
        .chain(effect.anchor)
    {
        commands.entity(part).try_insert(PartOf(entity));
    }
    commands.entity(entity).insert((effect, extra));
    entity
}

/// Destroys an effect: its parts go with it ([`PartOf`]), the nodes on the owner's hooks among them.
pub(crate) fn end(commands: &mut Commands, entity: Entity) {
    if let Ok(mut e) = commands.get_entity(entity) {
        e.try_despawn();
    }
}

/// `VfxManager::SyncEffectToOwner` (0x0079D580) each update, for every effect that follows its owner
/// ([`VisualEffect::follows`]): core's `follow_owner` gives its place in the level, its owner's position and, unless
/// its row is `FixedOrientation`, its owner's orientation (a fixed one keeps the orientation an effect is made with,
/// `UNTURNED`). The owner's place is its model's, which Paragon draws from the object's own; but for an item the exe
/// takes only the position from the model it is drawn on (`GetModelObject`'s `GetPlace`) and the orientation from the
/// item itself (`CCObject` +0x130), not from the weapon model, which swings with its wielder's hand. The effect's root stays its
/// owner's child, so it moves with its owner in the same frame; it is given the local transform that puts it at that
/// place at its own scale, so neither the owner's scale nor a turn of a fixed row's owner reaches it. Run before the
/// transforms are propagated, after everything that moves an owner.
pub(crate) fn follow_owners(
    effects: Query<&VisualEffect>,
    mut transforms: ParamSet<(TransformHelper, Query<&mut Transform>)>,
    roots: Query<Entity, With<crate::world::level::LevelRoot>>,
    table: Res<paragon_core::world::state::object_table::Objects>,
    objects: Query<(
        &paragon_core::world::state::object::Object,
        &paragon_core::world::state::object::place::Place,
    )>,
    mut placed: Local<Vec<(Entity, Transform)>>,
) {
    use crate::vector::{ToCore, ToGlam};
    use paragon_core::rendering::visual_effect::placement::{Place, UNTURNED, follow_owner};
    use paragon_core::world::state::object::ObjectType;
    let Ok(level_root) = roots.single() else { return };
    {
        let helper = transforms.p0();
        let Ok(level) = helper.compute_global_transform(level_root) else {
            return;
        };
        let to_level = level.affine().inverse();
        for effect in &effects {
            let Some(fixed_orientation) = effect.follows else {
                continue;
            };
            let Ok(owner) = helper.compute_global_transform(effect.owner) else {
                continue;
            };
            let owner_in_level = to_level * owner.affine();
            let (_, turn, at) = owner_in_level.to_scale_rotation_translation();
            let model_facing = (turn * Vec3::Y).core();
            let item_facing = effect
                .objects
                .owner
                .and_then(|id| objects.get(table.entity(id)?).ok())
                .filter(|(object, _)| object.kind == ObjectType::Item)
                .map(|(_, place)| place.orientation);
            let owner_place = Place {
                position: at.core(),
                orientation: item_facing.unwrap_or(model_facing),
            };
            let made = Place {
                position: owner_place.position,
                orientation: UNTURNED,
            };
            let place = follow_owner(made, owner_place, fixed_orientation);
            let rotation = if place.orientation == model_facing {
                turn
            } else {
                Quat::from_rotation_arc(Vec3::Y, place.orientation.glam().normalize())
            };
            let in_level = bevy::math::Affine3A::from_scale_rotation_translation(
                Vec3::splat(effect.scale),
                rotation,
                place.position.glam(),
            );
            let local = owner_in_level.inverse() * in_level;
            placed.push((effect.root, Transform::from_matrix(Mat4::from(local))));
        }
    }
    let mut writes = transforms.p1();
    for (root, local) in placed.drain(..) {
        if let Ok(mut transform) = writes.get_mut(root) {
            transform.set_if_neq(local);
        }
    }
}
