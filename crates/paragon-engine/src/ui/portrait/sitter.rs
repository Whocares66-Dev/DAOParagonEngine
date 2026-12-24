//! Preparing a portrait's subject and posing the offscreen figure.

use super::{PAPERDOLL, Rig};
use crate::render::material::character::{DaoCharacter, FaceHead};
use crate::world::level::figures::Paperdoll;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use paragon_assets::Clip;
use std::collections::HashMap;

/// What a party picker stage clone is drawn from (`GameModePartyPicker::CreateStageClone`, 0x007662A0): reverts any
/// active polymorph to `original_appearance` when non-zero before building the look.
pub(crate) fn sitter_look_for_stage(
    install: &paragon_assets::Index,
    world: &paragon_core::world::World,
    member: u32,
) -> (String, Option<paragon_assets::Look>) {
    let subject = world.get(member).map(|object| {
        (
            object,
            world.model_state(member),
            world.creature(member),
            world.holdings(member),
        )
    });
    sitter_look_inner(
        install,
        (member, world.hero(), true),
        subject,
        || crate::creature::character::worn_items(world, member),
        None,
        world.ecs().get_resource::<crate::creature::character::HeroMorphs>(),
    )
}

/// Typed-ECS counterpart so systems can build a portrait sitter's look without borrowing `&World`.
pub(crate) fn sitter_look_from_parts(
    install: &paragon_assets::Index,
    member: u32,
    hero: u32,
    subject: Option<(
        &paragon_core::world::state::object::Object,
        Option<&paragon_core::world::state::object::model_state::ModelState>,
        Option<&paragon_core::game::combat::CreatureData>,
        Option<&paragon_core::game::items::list_item_location::Holdings>,
    )>,
    worn: impl Fn() -> Vec<paragon_assets::LookItem>,
    paper: Option<&Paperdoll>,
    hero_morphs: Option<&crate::creature::character::HeroMorphs>,
) -> (String, Option<paragon_assets::Look>) {
    sitter_look_inner(install, (member, hero, false), subject, worn, paper, hero_morphs)
}

fn sitter_look_inner(
    install: &paragon_assets::Index,
    (member, hero, revert_polymorph): (u32, u32, bool),
    subject: Option<(
        &paragon_core::world::state::object::Object,
        Option<&paragon_core::world::state::object::model_state::ModelState>,
        Option<&paragon_core::game::combat::CreatureData>,
        Option<&paragon_core::game::items::list_item_location::Holdings>,
    )>,
    worn: impl Fn() -> Vec<paragon_assets::LookItem>,
    paper: Option<&Paperdoll>,
    hero_morphs: Option<&crate::creature::character::HeroMorphs>,
) -> (String, Option<paragon_assets::Look>) {
    if member == PAPERDOLL {
        return match paper.and_then(|p| p.look.clone()) {
            Some(look) => ("paperdoll".into(), Some(look)),
            None => (
                "default_player".into(),
                crate::creature::character::template_look(install, "default_player", None),
            ),
        };
    }
    let Some((object, model, creature, holdings)) = subject else {
        return (String::new(), None);
    };
    let resref = object.resref.clone();
    let appearance = if revert_polymorph {
        creature
            .and_then(|c| c.original_appearance)
            .filter(|&a| a != 0)
            .unwrap_or_else(|| model.map_or(0, |m| m.appearance))
    } else {
        model.map_or(0, |m| m.appearance)
    };
    let look = if member == hero {
        creature.zip(model).and_then(|(creature, _)| {
            crate::creature::character::hero_look_from_parts(creature, appearance, worn(), hero_morphs)
        })
    } else {
        crate::world::level::creature_spawn::creature_look_from_parts(
            install, object, creature, appearance, holdings, &worn,
        )
    }
    .or_else(|| crate::creature::character::template_look(install, &object.resref, holdings.is_some().then(&worn)));
    (resref, look)
}

/// Exact `source_entity -> cloned_entity` map captured atomically when [`copy_of`] cloned a figure.
///
/// Paperdoll dressing (`ui::paperdoll::dress`) reads this map directly instead of re-zipping
/// `iter_descendants(root)` against `iter_descendants(copy)` on a later frame, which deadlocked
/// whenever a freshly redressed companion gained non-mesh children (selection rings, sustained VFX
/// hooks) between the clone frame and the dress frame.
#[derive(Component)]
pub(crate) struct ClonedFrom(pub(crate) bevy::ecs::entity::EntityHashMap<Entity>);

/// Copy the figure's meshes, bones and materials into the paperdoll scene, without its animation
/// player, look-at or script object. Only the scale carries over from the world transform. Drawn
/// weapons are re-hung on their sheathed bones, and transient world VFX/projectile attachments
/// are dropped.
pub(crate) fn copy_of(
    commands: &mut Commands,
    root: Entity,
    layer: usize,
    translation: Vec3,
    rotation: Quat,
) -> Entity {
    let clone = commands.spawn_empty().id();
    commands.queue(move |world: &mut World| {
        use bevy::ecs::entity::{EntityCloner, EntityHashMap, EntityMapper};

        if world.get_entity(root).is_err() || world.get_entity(clone).is_err() {
            return;
        }
        let mut map = EntityHashMap::<Entity>::new();
        map.set_mapped(root, clone);
        let mut builder = EntityCloner::build_opt_in(world);
        // A bundle is a tuple of at most 15: the nodes and their hierarchy, what draws them, and the model's parts.
        builder.linked_cloning(true).allow::<(
            (
                Transform,
                Visibility,
                crate::creature::model_lod::NodeHidden,
                Name,
                bevy::animation::AnimationTargetId,
                ChildOf,
                Children,
            ),
            (
                Mesh3d,
                bevy::mesh::skinning::SkinnedMesh,
                MeshMaterial3d<DaoCharacter>,
                FaceHead,
                MeshMaterial3d<StandardMaterial>,
                crate::world::level::live_material::LiveMaterial,
                crate::render::render_path::PathMaterials,
                crate::render::render_path::AppliedMaterial,
            ),
            (
                crate::creature::model_parts::CrustHook,
                crate::creature::model_parts::HiddenFaceHook,
                crate::creature::model_parts::WeaponHolder,
                crate::creature::model_parts::PhysicsPart,
            ),
        )>();
        let mut cloner = builder.finish();
        cloner.clone_entity_mapped(world, root, &mut map);
        // Drop any cloned attached VFX effect meshes (e.g. Fade Shield's sphere) whose DaoVfxMesh
        // material is intentionally excluded from portrait/paperdoll clones, and any live world
        // projectiles (arrows held in hand or stuck in the body).
        let dropped_copies: Vec<(Entity, Entity)> = map
            .iter()
            .filter_map(|(&orig, &copy)| {
                world
                    .get_entity(orig)
                    .ok()
                    .is_some_and(|e| {
                        e.contains::<crate::render::vfx::start::EffectVisualMesh>()
                            || crate::render::arrows::is_projectile(e)
                    })
                    .then_some((orig, copy))
            })
            .collect();
        for (orig, copy) in dropped_copies {
            map.remove(&orig);
            if world.get_entity(copy).is_ok() {
                world.despawn(copy);
            }
        }
        map.retain(|_, &mut copy| world.get_entity(copy).is_ok());
        // The head bone and physics part scopes can be visited after their dependents, so use the completed entity map.
        for &copy in map.values() {
            if let Some(mut face) = world.get_mut::<FaceHead>(copy) {
                if let Some(&head) = map.get(&face.head) {
                    face.head = head;
                } else {
                    world.entity_mut(copy).remove::<FaceHead>();
                }
            }
            if let Some(mut part) = world.get_mut::<crate::creature::model_parts::PhysicsPart>(copy) {
                if let Some(&scope) = map.get(&part.scope) {
                    part.scope = scope;
                } else {
                    world
                        .entity_mut(copy)
                        .remove::<crate::creature::model_parts::PhysicsPart>();
                }
            }
        }
        // A paperdoll's paper creature (`GUIPaperdoll::RefreshPaperCreature` 0x007B8600) is built as a fresh
        // out-of-combat creature with sheathed weapons, so re-parent cloned weapon holders onto their sheathed
        // bones even when the live world figure has drawn them in combat.
        if let Some(figure) = world
            .get::<crate::creature::figure::HasFigure>(root)
            .map(crate::creature::figure::HasFigure::entity)
            && let Some(weapons) = world
                .get::<crate::world::level::creature_spawn::Weapons>(figure)
                .cloned()
        {
            for weapon in weapons.0 {
                if let (Some(&holder), Some(&sheathed)) = (map.get(&weapon.holder), map.get(&weapon.sheathed.0))
                    && let Ok(mut entity) = world.get_entity_mut(holder)
                {
                    entity.insert((ChildOf(sheathed), weapon.sheathed.1));
                }
            }
        }
        let scale = world.get::<Transform>(root).map_or(Vec3::ONE, |t| t.scale);
        if let Ok(mut entity) = world.get_entity_mut(clone) {
            entity.insert((
                Transform {
                    translation,
                    rotation,
                    scale,
                },
                Visibility::Inherited,
                RenderLayers::layer(layer),
                ClonedFrom(map),
            ));
        }
    });
    clone
}

/// Maps lowercased node names under `root` to their cloned entities for resetting and posing.
///
/// Equipment parts (`hm_arm_*`, `hm_hed_*`, `hm_ulm_*`, ...) each spawn their own non-skeleton `GOB`, `GOD`, and
/// `Root` nodes without [`bevy::animation::AnimationTargetId`]. Prefer animated skeleton nodes over duplicates, and
/// otherwise keep the first node seen so later equipment parts never shadow the skeleton's `root`.
pub(crate) fn collect_bones(
    root: Entity,
    children: &Query<&Children>,
    nodes: &Query<(&Name, Has<bevy::animation::AnimationTargetId>)>,
) -> HashMap<String, Entity> {
    let mut bones: HashMap<String, (Entity, bool)> = HashMap::new();
    for descendant in children.iter_descendants(root) {
        let Ok((name, is_target)) = nodes.get(descendant) else {
            continue;
        };
        let key = name.as_str().to_ascii_lowercase();
        bones
            .entry(key)
            .and_modify(|(entity, target)| {
                if is_target && !*target {
                    *entity = descendant;
                    *target = true;
                }
            })
            .or_insert((descendant, is_target));
    }
    bones.into_iter().map(|(name, (entity, _))| (name, entity)).collect()
}

/// Resets the cloned figure's `"body"` tilt node to identity and every named bone to its skeleton rest translation and
/// rotation (`ClipRest`), clearing any in-world run/swing/cast/look-at pose captured when the figure was cloned.
pub(crate) fn reset_to_rest(
    rest: Option<&crate::world::level::creature_spawn::ClipRest>,
    bones: &HashMap<String, Entity>,
    locals: &mut Query<&mut Transform, Without<Rig>>,
) {
    if let Some(&body) = bones.get("body")
        && let Ok(mut local) = locals.get_mut(body)
    {
        *local = Transform::IDENTITY;
    }
    let Some(rest) = rest else { return };
    for (name, &bone) in bones {
        let Ok(mut local) = locals.get_mut(bone) else {
            continue;
        };
        if let Some(&translation) = rest.0.get(name) {
            local.translation = translation;
        }
        if let Some(&rotation) = rest.2.get(name) {
            local.rotation = rotation;
        }
    }
}

/// The bones of the copy as a clip has them at a time (the portrait expression clip held at the row's Expression, or
/// the paperdoll's standing pause clip): rotations sampled, translations from the creature's rest.
pub(crate) fn pose(
    clip: &Clip,
    time: f32,
    rest: Option<&crate::world::level::creature_spawn::ClipRest>,
    bones: &HashMap<String, Entity>,
    locals: &mut Query<&mut Transform, Without<Rig>>,
) {
    let time = time.clamp(0.0, clip.length);
    for channel in &clip.channels {
        let Some(&bone) = bones.get(&channel.node) else {
            continue;
        };
        if channel.keys.is_empty() {
            continue;
        }
        let at = channel
            .keys
            .iter()
            .position(|(t, _)| *t >= time)
            .unwrap_or(channel.keys.len() - 1);
        let (before, after) = (channel.keys[at.saturating_sub(1)], channel.keys[at]);
        let span = after.0 - before.0;
        let f = if span > 1e-6 {
            ((time - before.0) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let Ok(mut local) = locals.get_mut(bone) else { continue };
        if channel.is_rotation {
            let q = |k: [f32; 4]| Quat::from_xyzw(k[0], k[1], k[2], k[3]).normalize();
            local.rotation = q(before.1).slerp(q(after.1), f);
        } else if channel.what == "translation" {
            let v = |k: [f32; 4]| Vec3::new(k[0], k[1], k[2]);
            let base = rest.and_then(|r| r.0.get(&channel.node)).copied().unwrap_or(Vec3::ZERO);
            // The figure's animation scale on the key, as on any clip it plays (`anim::bevy_clip_scaled`).
            let scale = Vec3::from_array(paragon_core::animation::character::clip_translation_scale(
                rest.map_or(Vec3::ONE, |r| r.1).to_array(),
                clip.ignore_scale,
            ));
            local.translation = base + scale * v(before.1).lerp(v(after.1), f);
        }
    }
}
