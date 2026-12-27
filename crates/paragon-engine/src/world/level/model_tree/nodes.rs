use super::{Assembly, SharedNode};
use crate::creature::model_parts::HiddenFaceHook;
use crate::world::level::quat;
use bevy::prelude::*;
use paragon_assets::NodeKind;
use paragon_core::animation::character::is_stump;

/// Tolerance for matching local translation and scale across merged parts' structural nodes.
const STRUCTURAL_EPS: f32 = 1e-4;

/// Returns `true` when `node` is a pure structural transform `'node'` (no mesh, cloth, crust hook,
/// weapon trail, or hidden neck stump) eligible for sharing across merged creature parts.
fn is_structural_node(node: &paragon_assets::Node, has_hook: bool) -> bool {
    node.kind == NodeKind::Node && node.mesh.is_none() && node.trail.is_none() && !has_hook && !is_stump(&node.name)
}

/// Returns `true` when two local transforms represent the same pose (invariant to quaternion sign).
fn transforms_match(a: Transform, b: Transform) -> bool {
    a.translation.abs_diff_eq(b.translation, STRUCTURAL_EPS)
        && a.rotation.dot(b.rotation).abs() >= 1.0 - STRUCTURAL_EPS
        && a.scale.abs_diff_eq(b.scale, STRUCTURAL_EPS)
}

/// Computes which nodes in `nodes` actually require an ECS entity if they cannot reuse an
/// existing shared bone/structural node.
///
/// - Lower LODs (`assembly.lower_lod`) supply alternate meshes/cloth only; non-mesh/non-cloth/
///   non-bone helper subtrees (such as duplicate `CrustHook*` and `eyeLookAt*` nodes) are excluded.
/// - Non-skeleton merged parts (`!skeleton`) only need meshes, cloth, bones, trails, active
///   `CrustHook`s, hidden stumps, `Prop01`, morphed nodes, and `eyeLookAt` on the head part.
/// - Skeleton models (`skeleton && !lower_lod`) keep their full rig except dead `crst` leaves
///   that carry no `CrustHook` component.
fn compute_needed_nodes(nodes: &[paragon_assets::Node], assembly: &Assembly, skeleton: bool) -> Vec<bool> {
    let mut needed = vec![false; nodes.len()];
    let mut key = String::new();
    for (i, node) in nodes.iter().enumerate() {
        let has_hook = !assembly.lower_lod && node.crust_hook.is_some();
        needed[i] = if assembly.lower_lod {
            node.mesh.is_some() || node.kind == NodeKind::Cloth || node.bone.is_some()
        } else if skeleton {
            let k = super::node_key(&node.name, &mut key);
            !(node.kind == NodeKind::Crust && !has_hook) && !matches!(k, "eye_leftlookat" | "eye_rightlookat")
        } else {
            let k = super::node_key(&node.name, &mut key);
            node.mesh.is_some()
                || node.kind == NodeKind::Cloth
                || node.bone.is_some()
                || node.trail.is_some()
                || has_hook
                || is_stump(&node.name)
                || matches!(
                    k,
                    "prop01"
                        | "root"
                        | "eyelookbackat"
                        | "headcanopyctrl"
                        | "tail01"
                        | "rightfootcontrol"
                        | "spinecontroller"
                )
                || (assembly.head_part && k == "eyelookat")
                || assembly.offsets.contains_key(k)
        };
    }
    // Any ancestor of a needed node is also needed so transforms and ChildOf chains remain intact.
    for i in (0..nodes.len()).rev() {
        if needed[i]
            && let Some(p) = nodes[i].parent
        {
            needed[p] = true;
        }
    }
    needed
}

/// Spawns the crust hooks of a face model hidden by a full-face helmet (`nodes`) that the figure lacks (`has_hook`),
/// each under the skeleton's bone it hangs from, as [`HiddenFaceHook`]s: an improvement over the exe, told there. A hook
/// another part has is left out, so an effect on it keeps the copies the exe makes.
pub(in crate::world::level) fn spawn_hidden_face_hooks(
    commands: &mut Commands,
    body: Entity,
    assembly: &Assembly,
    nodes: &[paragon_assets::Node],
    mut has_hook: impl FnMut(u8) -> bool,
) {
    for hook in nodes {
        let Some(id) = hook.crust_hook.filter(|&id| !has_hook(id)) else {
            continue;
        };
        // The nodes between the hook and the bone are the face's own, which nothing moves while it is hidden.
        let mut place = Transform::IDENTITY;
        let mut parent = body;
        let mut next = Some(hook);
        while let Some(node) = next {
            let key = node.name.to_ascii_lowercase();
            if node.bone.is_some()
                && let Some(&bone) = assembly.bones.get(&key)
            {
                parent = bone;
                break;
            }
            let offset = assembly.offsets.get(&key).copied().unwrap_or_default();
            place = Transform {
                translation: Vec3::from_array(node.translation) + offset,
                rotation: quat(node.rotation),
                scale: Vec3::splat(node.scale),
            } * place;
            next = node.parent.map(|p| &nodes[p]);
        }
        commands.spawn((
            Name::new(hook.name.clone()),
            HiddenFaceHook(id),
            place,
            Visibility::default(),
            ChildOf(parent),
        ));
    }
}

pub(super) fn spawn_nodes(
    commands: &mut Commands,
    parent: Entity,
    animated_by: Option<Entity>,
    assembly: &mut Assembly,
    skeleton: bool,
    nodes: &[paragon_assets::Node],
) -> Vec<(Entity, Mat4)> {
    let needed = compute_needed_nodes(nodes, assembly, skeleton);
    let mut spawned: Vec<(Entity, Mat4)> = Vec::with_capacity(nodes.len());
    let mut key = String::new();
    for (i, node) in nodes.iter().enumerate() {
        let local = Transform {
            translation: Vec3::from_array(node.translation),
            rotation: quat(node.rotation),
            scale: Vec3::splat(node.scale),
        };
        let key = super::node_key(&node.name, &mut key);
        if needed[i] {
            assembly.written.entry_ref(key).or_insert_with(|| node.name.clone());
            if let Some(p) = node.parent {
                assembly
                    .parent_of
                    .entry_ref(key)
                    .or_insert_with(|| nodes[p].name.to_ascii_lowercase());
            }
        }
        // The skin is bound to the bones' rest with the morph's offsets (the engine's rest, which
        // its skinning inverts), so an offset moves the pivot a clip turns a bone about, not the
        // vertices at rest: the morph's vertices are already where the face is.
        let posed = Transform {
            translation: local.translation + assembly.offsets.get(key).copied().unwrap_or_default(),
            ..local
        };
        let rest = node.parent.map_or(Mat4::IDENTITY, |p| spawned[p].1) * posed.to_matrix();
        let up = node
            .parent
            .and_then(|p| spawned.get(p))
            .map_or(parent, |&(entity, _)| entity);
        if assembly.lower_head
            && node.bone.is_some()
            && let Some(&shared) = assembly.face_bones.get(key)
        {
            spawned.push((shared, rest));
            continue;
        }
        if !skeleton
            && node.bone.is_some()
            && let Some(&shared) = assembly.bones.get(key)
        {
            // A head part's bone rests where the head model has it, the morph's offset added.
            if assembly.head_part {
                commands.entity(shared).insert(posed);
                assembly.translations.entry_ref(key).insert(posed.translation);
                assembly.rotations.entry_ref(key).insert(posed.rotation);
                if let Some(entry) = assembly.shared_nodes.get_mut(key)
                    && entry.entity == shared
                {
                    entry.transform = posed;
                }
            }
            spawned.push((shared, rest));
            continue;
        }
        let hook = (!assembly.lower_lod)
            .then_some(node.crust_hook)
            .flatten()
            .map(crate::creature::model_parts::CrustHook);
        let structural = is_structural_node(node, hook.is_some());
        if !skeleton
            && structural
            && let Some(&shared) = assembly.shared_nodes.get(key)
            && shared.parent == up
            && transforms_match(shared.transform, posed)
        {
            spawned.push((shared.entity, rest));
            continue;
        }
        if !needed[i] {
            spawned.push((Entity::PLACEHOLDER, rest));
            continue;
        }
        let stump = is_stump(&node.name);
        let visibility = if stump {
            Visibility::Hidden
        } else {
            Visibility::default()
        };
        // Attach animation target components to skeleton/placeable rig and mesh nodes (`NodeKind::Node` including
        // `GOB`/`GOD` for `god_rotation`, and `NodeKind::Mesh` such as door leaves and chest lids driven by
        // placeable state clips), skipping only crust hooks and cloth nodes. Bind by the node's MMH `xprt`
        // export target when present (`ModelAnimation::BindTracks` 0x008164C0), falling back to `node.name`.
        let animatable = skeleton && !matches!(node.kind, NodeKind::Crust | NodeKind::Cloth);
        let anim_key = node.anim_target.as_deref().unwrap_or(key);
        let animated = animatable.then_some(animated_by).flatten().map(|player| {
            (
                crate::creature::anim::target_of(anim_key),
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
        if stump {
            entity.insert(crate::creature::model_lod::NodeHidden(true));
        }
        // A weapon trail node's streak (trails.rs); lower LODs reuse the level-0 trail.
        if !assembly.lower_lod
            && let Some(trail) = &node.trail
        {
            entity.insert(crate::render::trails::WeaponTrail::new(trail, parent));
        }
        if structural {
            assembly.shared_nodes.entry_ref(key).or_insert(SharedNode {
                entity: entity.id(),
                parent: up,
                transform: posed,
            });
        }
        if assembly.head_part {
            assembly.face_bones.entry_ref(key).insert(entity.id());
        }
        if skeleton {
            if assembly.root.is_none()
                && node.kind == NodeKind::Node
                && node
                    .name
                    .eq_ignore_ascii_case(paragon_core::rendering::scene_object::ROOT_BONE)
            {
                assembly.root = Some(entity.id());
            }
            assembly.translations.entry_ref(key).insert(posed.translation);
            if anim_key != key {
                assembly.translations.entry_ref(anim_key).or_insert(posed.translation);
            }
            assembly.rotations.entry_ref(key).insert(posed.rotation);
            assembly.rest.entry_ref(key).insert(rest);
            assembly.bones.entry_ref(key).insert(entity.id());
        }
        spawned.push((entity.id(), rest));
    }

    spawned
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::model_parts::CrustHook;
    use paragon_assets::{MeshRef, Node, WeaponTrail};

    fn structural_node(name: &str, parent: Option<usize>, translation: [f32; 3], bone: Option<u32>) -> Node {
        Node {
            name: name.to_owned(),
            kind: NodeKind::Node,
            parent,
            translation,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone,
            crust_hook: None,
            mesh: None,
            trail: None,
            anim_target: None,
        }
    }

    fn mesh_node(name: &str, parent: Option<usize>) -> Node {
        Node {
            name: name.to_owned(),
            kind: NodeKind::Mesh,
            parent,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone: None,
            crust_hook: None,
            mesh: Some(MeshRef {
                chunk: "chunk".to_owned(),
                material: "mat".to_owned(),
                part: String::new(),
                bones_used: Vec::new(),
                cut_away: false,
                use_variation_tint: false,
                casts_shadow: true,
                is_vfx_mesh: false,
            }),
            trail: None,
            anim_target: None,
        }
    }

    #[test]
    fn merged_parts_share_identical_non_bone_structural_nodes_without_spawning_duplicates() {
        let mut world = World::new();
        let body_root = world.spawn_empty().id();
        let mut assembly = Assembly::default();

        // Skeleton model: GOB -> GOD -> Root (non-bone) -> Head (bone 0) -> eyeLookAt / Prop01 (non-bone) + body mesh.
        let skeleton_nodes = vec![
            structural_node("GOB", None, [0.0, 0.0, 0.0], None),
            structural_node("GOD", Some(0), [0.0, 0.0, 0.0], None),
            structural_node("Root", Some(1), [0.0, 0.0, 1.0], None),
            structural_node("Head", Some(2), [0.0, 0.0, 0.6], Some(0)),
            structural_node("eyeLookAt", Some(3), [0.0, 0.2, 0.1], None),
            structural_node("Prop01", Some(2), [0.2, 0.0, 0.3], None),
            structural_node("LeftSpawn", Some(2), [-0.3, 0.0, 0.2], None),
            structural_node("RightSpawn", Some(2), [0.3, 0.0, 0.2], None),
            mesh_node("BodyM1", Some(0)),
        ];

        let skel_spawned = {
            let mut commands = world.commands();
            let spawned = spawn_nodes(&mut commands, body_root, None, &mut assembly, true, &skeleton_nodes);
            world.flush();
            spawned
        };
        let count_after_skeleton = world.query::<&Name>().iter(&world).count();
        assert_eq!(count_after_skeleton, skeleton_nodes.len());

        // Merged part (e.g. gloves/helm): same structural hierarchy + its own mesh node.
        let part_nodes = vec![
            structural_node("GOB", None, [0.0, 0.0, 0.0], None),
            structural_node("GOD", Some(0), [0.0, 0.0, 0.0], None),
            structural_node("Root", Some(1), [0.0, 0.0, 1.0], None),
            structural_node("Head", Some(2), [0.0, 0.0, 0.6], Some(0)),
            structural_node("eyeLookAt", Some(3), [0.0, 0.2, 0.1], None),
            structural_node("Prop01", Some(2), [0.2, 0.0, 0.3], None),
            structural_node("LeftSpawn", Some(2), [-0.3, 0.0, 0.2], None),
            structural_node("RightSpawn", Some(2), [0.3, 0.0, 0.2], None),
            mesh_node("GlovesM1", Some(0)),
        ];

        let part_spawned = {
            let mut commands = world.commands();
            let spawned = spawn_nodes(&mut commands, body_root, None, &mut assembly, false, &part_nodes);
            world.flush();
            spawned
        };

        // Only the 1 new mesh entity should have been spawned; all 8 structural nodes are reused!
        assert_eq!(world.query::<&Name>().iter(&world).count(), count_after_skeleton + 1);
        for i in 0..8 {
            assert_eq!(
                part_spawned[i].0, skel_spawned[i].0,
                "structural node {} should be shared",
                part_nodes[i].name
            );
        }
        assert_ne!(part_spawned[8].0, skel_spawned[8].0, "mesh nodes must remain distinct");
        assert_eq!(
            world.get::<ChildOf>(part_spawned[8].0).unwrap().parent(),
            skel_spawned[0].0,
            "merged mesh must parent under shared GOB"
        );
    }

    #[test]
    fn non_matching_transforms_parents_meshes_trails_and_hooks_stay_distinct() {
        let mut world = World::new();
        let body_root = world.spawn_empty().id();
        let mut assembly = Assembly::default();

        let skeleton_nodes = vec![
            structural_node("GOB", None, [0.0, 0.0, 0.0], None),
            structural_node("Head", Some(0), [0.0, 0.0, 1.6], Some(0)),
            structural_node("eyeLookAt", Some(1), [0.0, 0.2, 0.1], None),
            structural_node("Prop01", Some(0), [0.1, 0.0, 0.0], None),
            mesh_node("SharedName", Some(0)),
            Node {
                name: "TrailNode".to_owned(),
                kind: NodeKind::Node,
                parent: Some(0),
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: 1.0,
                bone: None,
                crust_hook: None,
                mesh: None,
                trail: Some(WeaponTrail {
                    material: "trail".to_owned(),
                    segment_length: 0.5,
                    duration: 0.2,
                    use_variation_tint: false,
                }),
                anim_target: None,
            },
            Node {
                name: "ClothNode".to_owned(),
                kind: NodeKind::Cloth,
                parent: Some(0),
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: 1.0,
                bone: None,
                crust_hook: None,
                mesh: None,
                trail: None,
                anim_target: None,
            },
        ];

        let skel_spawned = {
            let mut commands = world.commands();
            let spawned = spawn_nodes(&mut commands, body_root, None, &mut assembly, true, &skeleton_nodes);
            world.flush();
            spawned
        };
        let count_after_skeleton = world.query::<&Name>().iter(&world).count();

        // Head part with:
        // - morphed eyeLookAt (offset transform -> must NOT share)
        // - Prop01 under Head instead of GOB (different parent -> must NOT share)
        // - mesh node with same name as skeleton's mesh -> must NOT share
        // - weapon trail node -> must NOT share
        // - cloth node -> must NOT share
        assembly.head_part = true;
        assembly
            .offsets
            .insert("eyelookat".to_owned(), Vec3::new(0.0, 0.05, 0.0));
        let part_nodes = vec![
            structural_node("GOB", None, [0.0, 0.0, 0.0], None),
            structural_node("Head", Some(0), [0.0, 0.0, 1.6], Some(0)),
            structural_node("eyeLookAt", Some(1), [0.0, 0.2, 0.1], None),
            structural_node("Prop01", Some(1), [0.1, 0.0, 0.0], None),
            mesh_node("SharedName", Some(0)),
            Node {
                name: "TrailNode".to_owned(),
                kind: NodeKind::Node,
                parent: Some(0),
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: 1.0,
                bone: None,
                crust_hook: None,
                mesh: None,
                trail: Some(WeaponTrail {
                    material: "trail".to_owned(),
                    segment_length: 0.5,
                    duration: 0.2,
                    use_variation_tint: false,
                }),
                anim_target: None,
            },
            Node {
                name: "ClothNode".to_owned(),
                kind: NodeKind::Cloth,
                parent: Some(0),
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: 1.0,
                bone: None,
                crust_hook: None,
                mesh: None,
                trail: None,
                anim_target: None,
            },
        ];

        let part_spawned = {
            let mut commands = world.commands();
            let spawned = spawn_nodes(&mut commands, body_root, None, &mut assembly, false, &part_nodes);
            world.flush();
            spawned
        };

        // GOB and Head shared; the other 5 must spawn distinct entities.
        assert_eq!(part_spawned[0].0, skel_spawned[0].0);
        assert_eq!(part_spawned[1].0, skel_spawned[1].0);
        for i in 2..part_nodes.len() {
            assert_ne!(
                part_spawned[i].0, skel_spawned[i].0,
                "node {} must stay distinct",
                part_nodes[i].name
            );
        }
        assert_eq!(world.query::<&Name>().iter(&world).count(), count_after_skeleton + 5);
        assert_eq!(assembly.face_bones.get("eyelookat").copied(), Some(part_spawned[2].0));
    }

    #[test]
    fn lower_head_lod_reuses_face_bones_and_shared_structural_nodes() {
        let mut world = World::new();
        let body_root = world.spawn_empty().id();
        let mut assembly = Assembly {
            head_part: true,
            ..Assembly::default()
        };

        // LOD0 head spawns GOB (structural), Jaw (face bone), and FaceM1 (mesh).
        let lod0_head = vec![
            structural_node("GOB", None, [0.0, 0.0, 0.0], None),
            structural_node("Jaw", Some(0), [0.0, 0.0, 0.1], Some(1)),
            mesh_node("FaceM1", Some(0)),
        ];
        let lod0_spawned = {
            let mut commands = world.commands();
            let spawned = spawn_nodes(&mut commands, body_root, None, &mut assembly, false, &lod0_head);
            world.flush();
            spawned
        };
        let count_after_lod0 = world.query::<&Name>().iter(&world).count();
        assert_eq!(count_after_lod0, 3);

        // Lower-LOD head shares GOB (via shared_nodes) and Jaw (via face_bones), spawning only its mesh.
        assembly.head_part = false;
        assembly.lower_head = true;
        let lod2_head = vec![
            structural_node("GOB", None, [0.0, 0.0, 0.0], None),
            structural_node("Jaw", Some(0), [0.0, 0.0, 0.1], Some(1)),
            mesh_node("FaceM1_2", Some(0)),
        ];
        let lod2_spawned = {
            let mut commands = world.commands();
            let spawned = spawn_nodes(&mut commands, body_root, None, &mut assembly, false, &lod2_head);
            world.flush();
            spawned
        };

        assert_eq!(world.query::<&Name>().iter(&world).count(), count_after_lod0 + 1);
        assert_eq!(lod2_spawned[0].0, lod0_spawned[0].0, "GOB should be shared");
        assert_eq!(lod2_spawned[1].0, lod0_spawned[1].0, "Jaw face bone should be shared");
        assert_ne!(lod2_spawned[2].0, lod0_spawned[2].0, "LOD2 mesh must be distinct");
    }

    /// Improvement over the exe (#628): a hidden face gives the figure the hooks it lacks, on the skeleton's own bone,
    /// and nothing else of the face.
    #[test]
    fn a_hidden_face_leaves_its_missing_hooks_on_the_skeletons_bone() {
        let mut world = World::new();
        let body = world.spawn_empty().id();
        let head = world.spawn(ChildOf(body)).id();
        let assembly = Assembly {
            bones: [("head".to_owned(), head)].into_iter().collect(),
            offsets: [("headbase".to_owned(), Vec3::new(0.0, 0.5, 0.0))]
                .into_iter()
                .collect(),
            ..Assembly::default()
        };
        let hook = |name: &str, parent, translation, id| Node {
            kind: NodeKind::Crust,
            crust_hook: Some(id),
            ..structural_node(name, Some(parent), translation, None)
        };
        let nodes = [
            structural_node("GOB", None, [9.0, 9.0, 9.0], None),
            structural_node("Head", Some(0), [0.0, 0.0, 1.6], Some(0)),
            structural_node("headBase", Some(1), [0.0, 0.0, 0.1], None),
            mesh_node("FaceM1", Some(2)),
            hook("CrustHook5", 2, [0.2, 0.0, 0.0], 5),
            hook("CrustHook6", 1, [0.0; 3], 6),
        ];
        spawn_hidden_face_hooks(&mut world.commands(), body, &assembly, &nodes, |id| id == 6);
        world.flush();
        let made: Vec<_> = world
            .query::<(&HiddenFaceHook, &Transform, &ChildOf)>()
            .iter(&world)
            .map(|(hook, place, parent)| (hook.0, place.translation, parent.parent()))
            .collect();
        assert_eq!(made, [(5, Vec3::new(0.2, 0.5, 0.1), head)]);
        assert_eq!(world.query::<&Name>().iter(&world).count(), 1);
        assert_eq!(world.query::<&CrustHook>().iter(&world).count(), 0);
    }

    #[test]
    fn lower_lod_and_merged_parts_skip_dead_crust_hooks_and_eye_helper_subtrees() {
        let mut world = World::new();
        let body_root = world.spawn_empty().id();
        let mut assembly = Assembly::default();

        let skeleton_nodes = vec![
            structural_node("GOB", None, [0.0, 0.0, 0.0], None),
            structural_node("GOD", Some(0), [0.0, 0.0, 0.0], None),
            structural_node("Head", Some(1), [0.0, 0.0, 1.6], Some(0)),
            mesh_node("BodyM1", Some(0)),
            Node {
                name: "CrustHook1".to_owned(),
                kind: NodeKind::Crust,
                parent: Some(2),
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: 1.0,
                bone: None,
                crust_hook: Some(1),
                mesh: None,
                trail: None,
                anim_target: None,
            },
        ];
        let player = world.spawn_empty().id();
        let skel_spawned = {
            let mut commands = world.commands();
            let spawned = spawn_nodes(
                &mut commands,
                body_root,
                Some(player),
                &mut assembly,
                true,
                &skeleton_nodes,
            );
            world.flush();
            spawned
        };
        let count_after_skeleton = world.query::<&Name>().iter(&world).count();
        assert_eq!(count_after_skeleton, 5);
        // GOB, GOD (driven by `god_rotation` in locomotion clips), bones, and mesh (`mshh`, e.g. door leaves /
        // chest lids) receive AnimationTargetId; crust hook (`crst`) nodes do not.
        assert!(
            world
                .get::<bevy::animation::AnimationTargetId>(skel_spawned[0].0)
                .is_some()
        );
        assert!(
            world
                .get::<bevy::animation::AnimationTargetId>(skel_spawned[1].0)
                .is_some()
        );
        assert!(
            world
                .get::<bevy::animation::AnimationTargetId>(skel_spawned[2].0)
                .is_some()
        );
        assert!(
            world
                .get::<bevy::animation::AnimationTargetId>(skel_spawned[3].0)
                .is_some()
        );
        assert!(
            world
                .get::<bevy::animation::AnimationTargetId>(skel_spawned[4].0)
                .is_none()
        );

        // Merged non-head armor part containing dead crst hooks and eyeLookAt* helpers.
        let part_nodes = vec![
            structural_node("GOB", None, [0.0, 0.0, 0.0], None),
            structural_node("GOD", Some(0), [0.0, 0.0, 0.0], None),
            structural_node("Head", Some(1), [0.0, 0.0, 1.6], Some(0)),
            structural_node("eyeLookAtBase", Some(2), [0.0, 0.1, 0.0], None),
            structural_node("eyeLookAt", Some(3), [0.0, 0.2, 0.0], None),
            structural_node("eye_LeftLookat", Some(4), [-0.05, 0.0, 0.0], None),
            structural_node("eye_RightLookat", Some(4), [0.05, 0.0, 0.0], None),
            Node {
                name: "CrustHook1".to_owned(),
                kind: NodeKind::Crust,
                parent: Some(2),
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: 1.0,
                bone: None,
                crust_hook: None,
                mesh: None,
                trail: None,
                anim_target: None,
            },
            mesh_node("GlovesM1", Some(0)),
        ];
        let part_spawned = {
            let mut commands = world.commands();
            let spawned = spawn_nodes(&mut commands, body_root, None, &mut assembly, false, &part_nodes);
            world.flush();
            spawned
        };
        // Only GlovesM1 should be spawned; all 5 eye/crst helper nodes must be excluded at spawn time.
        assert_eq!(world.query::<&Name>().iter(&world).count(), count_after_skeleton + 1);
        assert_eq!(part_spawned[0].0, skel_spawned[0].0);
        assert_eq!(part_spawned[1].0, skel_spawned[1].0);
        assert_eq!(part_spawned[2].0, skel_spawned[2].0);
        assert_eq!(part_spawned[3].0, Entity::PLACEHOLDER);
        assert_eq!(part_spawned[7].0, Entity::PLACEHOLDER);
        assert_ne!(part_spawned[8].0, Entity::PLACEHOLDER);

        // Lower LOD of a part with its own CrustHook + eye helpers + Prop01 must only spawn its mesh.
        assembly.lower_lod = true;
        let lod2_nodes = vec![
            structural_node("GOB", None, [0.0, 0.0, 0.0], None),
            structural_node("Head", Some(0), [0.0, 0.0, 1.6], Some(0)),
            structural_node("Prop01", Some(1), [0.1, 0.0, 0.0], None),
            Node {
                name: "CrustHook2".to_owned(),
                kind: NodeKind::Crust,
                parent: Some(1),
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: 1.0,
                bone: None,
                crust_hook: None,
                mesh: None,
                trail: None,
                anim_target: None,
            },
            mesh_node("GlovesM1_2", Some(0)),
        ];
        let lod2_spawned = {
            let mut commands = world.commands();
            let spawned = spawn_nodes(&mut commands, body_root, None, &mut assembly, false, &lod2_nodes);
            world.flush();
            spawned
        };
        assert_eq!(world.query::<&Name>().iter(&world).count(), count_after_skeleton + 2);
        assert_eq!(lod2_spawned[2].0, Entity::PLACEHOLDER);
        assert_eq!(lod2_spawned[3].0, Entity::PLACEHOLDER);
        assert_ne!(lod2_spawned[4].0, Entity::PLACEHOLDER);
    }

    #[test]
    fn sibling_meshes_sharing_xprt_anim_target_both_animate() {
        use bevy::animation::{AnimationPlugin, AnimationTargetId};
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin));

        let mut uprights = mesh_node("P_Portcullis_01", Some(0));
        uprights.anim_target = Some("p_portcullis_01".to_owned());
        let mut boards = mesh_node("atr_plc_portcullis_boards", Some(0));
        boards.anim_target = Some("p_portcullis_01".to_owned());
        let nodes = vec![structural_node("GOB", None, [0.0; 3], None), uprights, boards];

        let root = app.world_mut().spawn_empty().id();
        let mut assembly = Assembly::default();
        let spawned = {
            let mut commands = app.world_mut().commands();
            let spawned = spawn_nodes(&mut commands, root, Some(root), &mut assembly, true, &nodes);
            app.world_mut().flush();
            spawned
        };

        let expected = crate::creature::anim::target_of("p_portcullis_01");
        assert_eq!(app.world().get::<AnimationTargetId>(spawned[1].0), Some(&expected));
        assert_eq!(app.world().get::<AnimationTargetId>(spawned[2].0), Some(&expected));
        assert_eq!(assembly.translations.get("p_portcullis_01"), Some(&Vec3::ZERO));

        let clip = paragon_assets::Clip {
            length: 0.033,
            additive: false,
            is_override: false,
            ignore_scale: false,
            channels: vec![paragon_assets::ClipChannel {
                node: "p_portcullis_01".to_owned(),
                what: "translation".to_owned(),
                is_rotation: false,
                keys: vec![(0.0, [0.0, 0.0, 4.04, 0.0])],
            }],
        };
        let bevy_clip = crate::creature::anim::bevy_clip(&clip, &assembly.translations);
        let clip_handle = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(bevy_clip);
        let mut graph = AnimationGraph::new();
        let clip_node = graph.add_clip(clip_handle, 1.0, graph.root);
        let graph_handle = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
        let mut player = AnimationPlayer::default();
        player.play(clip_node).repeat();
        app.world_mut()
            .entity_mut(root)
            .insert((player, AnimationGraphHandle(graph_handle)));

        app.update();
        app.update();
        let upright_z = app.world().get::<Transform>(spawned[1].0).unwrap().translation.z;
        let boards_z = app.world().get::<Transform>(spawned[2].0).unwrap().translation.z;
        assert!((upright_z - 4.04).abs() < 1e-3, "uprights z = {upright_z}");
        assert!((boards_z - 4.04).abs() < 1e-3, "boards z = {boards_z}");
    }
}
