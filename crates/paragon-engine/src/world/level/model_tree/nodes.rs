use super::Assembly;
use crate::world::level::quat;
use bevy::prelude::*;
use paragon_core::animation::character::is_stump;

pub(super) fn spawn_nodes(
    commands: &mut Commands,
    parent: Entity,
    animated_by: Option<Entity>,
    assembly: &mut Assembly,
    skeleton: bool,
    nodes: &[paragon_assets::Node],
    effect: Option<&paragon_assets::Effect>,
) -> Vec<(Entity, Mat4)> {
    let mut spawned: Vec<(Entity, Mat4)> = Vec::with_capacity(nodes.len());
    let mut key = String::new();
    for node in nodes {
        let local = Transform {
            translation: Vec3::from_array(node.translation),
            rotation: quat(node.rotation),
            scale: Vec3::splat(node.scale),
        };
        let key = super::node_key(&node.name, &mut key);
        assembly.written.entry_ref(key).or_insert_with(|| node.name.clone());
        if let Some(p) = node.parent {
            assembly
                .parent_of
                .entry_ref(key)
                .or_insert_with(|| nodes[p].name.to_ascii_lowercase());
        }
        // The skin is bound to the bones' rest with the morph's offsets (the engine's rest, which
        // its skinning inverts), so an offset moves the pivot a clip turns a bone about, not the
        // vertices at rest: the morph's vertices are already where the face is.
        let posed = Transform {
            translation: local.translation + assembly.offsets.get(key).copied().unwrap_or_default(),
            ..local
        };
        let rest = node.parent.map_or(Mat4::IDENTITY, |p| spawned[p].1) * posed.to_matrix();
        if !skeleton
            && node.bone.is_some()
            && let Some(&shared) = assembly.bones.get(key)
        {
            // A head part's bone rests where the head model has it, the morph's offset added.
            if assembly.head_part {
                commands.entity(shared).insert(posed);
                assembly.translations.entry_ref(key).insert(posed.translation);
                assembly.rotations.entry_ref(key).insert(posed.rotation);
            }
            spawned.push((shared, rest));
            continue;
        }
        let up = node
            .parent
            .and_then(|p| spawned.get(p))
            .map_or(parent, |&(entity, _)| entity);
        let visibility = if is_stump(&node.name) {
            Visibility::Hidden
        } else {
            Visibility::default()
        };
        let hook = effect
            .and_then(|e| e.items.get(spawned.len())?.crust_hook)
            .map(crate::creature::model_parts::CrustHook);
        let animated = skeleton.then_some(animated_by).flatten().map(|player| {
            (
                crate::creature::anim::target_of(key),
                bevy::animation::AnimatedBy(player),
            )
        });
        let base = (Name::new(node.name.clone()), posed, visibility, ChildOf(up));
        let mut entity = match (hook, animated) {
            (Some(hook), Some(anim)) => commands.spawn((base, hook, anim)),
            (Some(hook), None) => commands.spawn((base, hook)),
            (None, Some(anim)) => commands.spawn((base, anim)),
            (None, None) => commands.spawn(base),
        };
        // A weapon trail node's streak (trails.rs).
        if let Some(trail) = &node.trail {
            entity.insert(crate::render::trails::WeaponTrail::new(trail, parent));
        }
        if assembly.head_part {
            assembly.face_bones.entry_ref(key).insert(entity.id());
        }
        if skeleton {
            if assembly.root.is_none()
                && node.kind == "node"
                && node
                    .name
                    .eq_ignore_ascii_case(paragon_core::rendering::scene_object::ROOT_BONE)
            {
                assembly.root = Some(entity.id());
            }
            assembly.translations.entry_ref(key).insert(posed.translation);
            assembly.rotations.entry_ref(key).insert(posed.rotation);
            assembly.rest.entry_ref(key).insert(rest);
            assembly.bones.entry_ref(key).insert(entity.id());
        }
        spawned.push((entity.id(), rest));
    }

    spawned
}
