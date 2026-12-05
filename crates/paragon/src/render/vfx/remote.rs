//! An effect's remote material on the figure it is a crust of (the Spirit of Valor's ghost, the level-up flash): the
//! top effect of each owner by priority lays its tint, falloff and alpha on the figure's character materials, and
//! takes them off when it is gone (0x0079F7A0, 0x00546350, 0x00546490).

use crate::render::vfx::asset::EffectAsset;
use crate::render::vfx::playing::VisualEffect;
use crate::scripting::rules;
use bevy::ecs::entity::EntityHashMap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::rendering::emitter::decal_file;

/// An owner whose character materials carry an effect's remote material (`remote_materials`).
#[derive(Component)]
pub(crate) struct RemoteOn;

/// One remote material on a figure, whichever the crust attaches and the top effect's choice laid last (0x0079F7A0), kept
/// through its effect's cessation until something else is laid or the effect is gone. A crust effect's remote material
/// on the figure it is a crust of (the Spirit of Valor's ghost, 3007): the engine
/// lays it on every material of the target that takes it, in the creature's own pass (0x00546350, 0x004F8F50; lib-agent-2's
/// ghost-remote note, 2026-10-20), and takes it off when the effect is gone (0x00546490). Here its two vectors are
/// set on the figure's character materials while the effect plays, and put back to none after: on each mesh, the one
/// bound, its own, and, for a mesh the camera has faded, the one it had before the fade (#237: the level-up flash's
/// light gave the hero's meshes copies for its 5 s, and the reset reached only those, so the materials they got back
/// stayed red). The holders' choices are read over the rules by [`remote_choices`].
pub(crate) fn remote_materials(
    In(choices): In<RemoteChoices>,
    mut commands: Commands,
    mut laid: Local<HashMap<Entity, Entity>>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    children: Query<&Children>,
    handles: Query<&MeshMaterial3d<crate::render::material::character::DaoCharacter>>,
    paths: Query<&crate::render::render_path::PathMaterials>,
    faded: Query<&crate::render::material_fade::CameraFaded>,
    marked: Query<Entity, With<RemoteOn>>,
    mut materials: ResMut<Assets<crate::render::material::character::DaoCharacter>>,
    install: Res<crate::world::level::Install>,
    defaults: Res<crate::render::material::DefaultTextures>,
    mut images: ResMut<Assets<Image>>,
    mut decals: Local<HashMap<String, Handle<Image>>>,
) {
    // The effects playing, in the order they were applied (ids rise as they are).
    let mut list: Vec<Candidate> = effects
        .iter()
        .map(|(entity, e)| Candidate {
            entity,
            owner: e.owner,
            key: e.key,
            removed: e.removed,
            lays: crust_attached(&e.asset) && e.remote.is_some(),
        })
        .collect();
    list.sort_by_key(|c| c.key.map_or(i32::MAX, |k| k.1));
    // Whether any material of the owner takes a remote material's decal (`mml_tRMPDecal`, 0x004FF330): every character
    // material does, as `set` below lays it on each.
    let takes_decal = |owner: Entity| {
        std::iter::once(owner).chain(children.iter_descendants(owner)).any(|e| {
            handles.contains(e)
                || paths
                    .get(e)
                    .is_ok_and(|p| matches!(p.vanilla, crate::render::render_path::Vanilla::Character(_)))
        })
    };
    // The owner lays an effect's material (0x00546350): only where a material of its takes the decal.
    let lay = |laid: &mut HashMap<Entity, Entity>, owner: Entity, effect: Entity| {
        let mut slot = laid.get(&owner).copied();
        if paragon_core::rendering::remote_material::apply_remote_material(&mut slot, Some(effect), takes_decal(owner))
        {
            laid.insert(owner, effect);
        }
    };
    // An effect gone takes its material off, if it is the one laid (0x00546490); nothing is chosen then.
    // Here an owner's slot holds the effect whose material is laid, and the materials are put back below.
    laid.retain(|_, effect| {
        let gone = (!effects.contains(*effect)).then_some(*effect);
        let mut slot = Some(*effect);
        paragon_core::rendering::remote_material::remove_remote_material(&mut slot, gone.as_ref());
        slot.is_some()
    });
    for c in &list {
        let Ok((_, mut e)) = effects.get_mut(c.entity) else {
            continue;
        };
        // The crust attach lays its material (0x0054D860's dependency, slot 7: 0x00568C90); then the apply's selection
        // (0x007A00A0: flag set) lays another's only where its Priority is strictly above this one's.
        if !e.remote_attached {
            e.remote_attached = true;
            // The owner is told of the effect attached to it (slot 79, 0x00549970). Only the crust attach
            // (0x00543BD0) attaches an effect's object to the owner's GOB by an `ObjectAttachDependency`; here a
            // remote material is named by its effect.
            let dependents = crust_attached(&e.asset).then_some(paragon_core::rendering::remote_material::Dependent {
                object_attach: true,
                child: c.entity,
            });
            if let Some((owner, child)) =
                paragon_core::rendering::remote_material::on_attached(Some(c.owner), Some(c.entity))
                && let Some(effect) = paragon_core::rendering::remote_material::on_object_attached(
                    Some(&child),
                    e.remote.map(|_| child),
                    dependents.as_slice(),
                )
            {
                lay(&mut laid, owner, effect);
            }
            if let Some(&chosen) = choices.attached.get(&c.entity)
                && let Some(effect) = apply_remote_material(&list, chosen)
            {
                lay(&mut laid, c.owner, effect);
            }
        }
        // Its removal's selection (0x007A0150: flag clear) chooses among the others from a baseline of 0.
        if e.removed && !e.remote_removed {
            e.remote_removed = true;
            if let Some(&chosen) = choices.removed.get(&c.entity)
                && let Some(effect) = apply_remote_material(&list, chosen)
            {
                lay(&mut laid, c.owner, effect);
            }
        }
    }
    let mut wanted: HashMap<Entity, ([Vec4; 2], Handle<Image>)> = HashMap::new();
    for (&owner, &effect) in laid.iter() {
        let Some(r) = effects.get(effect).ok().and_then(|(_, e)| e.remote) else {
            continue;
        };
        // The decal its model names, as stored (the shader works in the game's gamma space), read once.
        let file = decal_file(
            effects
                .get(effect)
                .map_or("", |(_, e)| e.asset.effect.remote_decal.as_str()),
        );
        let decal = decals
            .entry(file.clone())
            .or_insert_with(
                || match crate::world::level::pictures::read_image(&install.0, &file, false) {
                    Ok(image) => images.add(image),
                    Err(e) => {
                        warn!("remote material decal {file}: {e}");
                        defaults.white.clone()
                    }
                },
            )
            .clone();
        // The effect's own colour (RM.owner + 0x2D4) is taken as white, its default.
        wanted.insert(
            owner,
            (
                crate::render::material::character::provide_remote_material_params(Some(&r), None),
                decal,
            ),
        );
    }
    let none = (
        crate::render::material::character::provide_remote_material_params(None, None),
        defaults.white.clone(),
    );
    let mut set = |owner: Entity, (rmp, decal): &([Vec4; 2], Handle<Image>)| {
        for e in std::iter::once(owner).chain(children.iter_descendants(owner)) {
            let bound = handles.get(e).ok().map(|h| &h.0);
            let path = paths.get(e).ok().and_then(|p| match &p.vanilla {
                crate::render::render_path::Vanilla::Character(h) => Some(h),
                _ => None,
            });
            let before = faded.get(e).ok().and_then(|f| f.original_character());
            for handle in bound.into_iter().chain(path).chain(before) {
                if materials
                    .get(handle)
                    .is_some_and(|m| m.params.rmp != *rmp || m.remote_decal != *decal)
                    && let Some(mut m) = materials.get_mut(handle)
                {
                    m.params.rmp = *rmp;
                    m.remote_decal = decal.clone();
                }
            }
        }
    };
    for (&owner, laying) in &wanted {
        set(owner, laying);
        commands.entity(owner).try_insert(RemoteOn);
    }
    for owner in &marked {
        if !wanted.contains_key(&owner) {
            set(owner, &none);
            commands.entity(owner).try_remove::<RemoteOn>();
        }
    }
}

/// The holders' choices the effects ask for this frame, by effect: at its attach (`applying`), for an effect not yet seen
/// attached, and at its removal, for one taken off and not yet seen removed. Only an effect with a key (its holder and its
/// id there) asks.
#[derive(Default)]
pub(crate) struct RemoteChoices {
    attached: EntityHashMap<Option<(u32, i32)>>,
    removed: EntityHashMap<Option<(u32, i32)>>,
}

/// The holder's choice (core's `covering_visual`, 0x0079F7A0) for each effect [`remote_materials`] will ask it for, read over
/// the rules: of the effect of its key, its flag `applying` at the attach and clear at the removal; an effect its holder no
/// longer lists is not applied.
pub(crate) fn remote_choices(
    world: &World,
    effects: Query<(Entity, &VisualEffect)>,
    install: Res<crate::world::level::Install>,
) -> RemoteChoices {
    let w = rules::rules(world);
    let data = crate::scripting::install_data::InstallData::new(&install.0, None);
    let choose = |(holder, id): (u32, i32), applying: bool| {
        let effect = w.get(holder).and_then(|o| o.effects.valid_of(id));
        if applying && effect.is_none() {
            return None;
        }
        paragon_core::game::effects::covering_visual(&data, w, holder, effect, applying).map(|top| (holder, top))
    };
    let mut choices = RemoteChoices::default();
    for (entity, e) in &effects {
        let Some(key) = e.key else { continue };
        if !e.remote_attached {
            choices.attached.insert(entity, choose(key, true));
        }
        if e.removed && !e.remote_removed {
            choices.removed.insert(entity, choose(key, false));
        }
    }
    choices
}

/// An effect as the top effect's choice sees it.
#[derive(Clone, Copy)]
struct Candidate {
    entity: Entity,
    owner: Entity,
    /// The holder and the effect's id on it in the script world; None for an instant effect.
    key: Option<(u32, i32)>,
    /// Its visual taken off its holder (0x007A0150): no longer the visual of its effect's handle.
    removed: bool,
    /// Crust-attached with a remote material: the only kind 0x0079ECA0 and slot 79 (0x00549970) lay.
    lays: bool,
}

/// Whether an effect's attach is a crust's (0x0079D690: the row's CrustEffect and a crust map in its model; effect +0x440).
/// Asked only of an effect made or about to be made on an owner drawn, so the owner, its model and the effect's object
/// are there (the starts skip an owner not drawn before they ask), and the model itself is the caller's entity.
pub(crate) fn crust_attached(asset: &EffectAsset) -> bool {
    let crust_map = asset.effect.items.iter().any(|i| i.crust_hook.is_some());
    paragon_core::rendering::visual_effect::placement::attach_to_owner_model(
        Some(Some(())),
        None,
        true,
        asset.row.crust,
        crust_map,
    )
    .is_some_and(|a| a.crust_bound())
}

/// `VfxManager::ApplyRemoteMaterial` (0x0079ECA0) on the top effect `SelectTopEffectVisual` (0x0079F7A0) chose, by its key:
/// the visual playing for it (not one already taken off) is the effect whose material the owner lays (the object's
/// 0x00546350) if it is crust-attached with one (0x0079ECB8); none chosen, or one that does not lay, gives none and
/// leaves the material laid as it is.
fn apply_remote_material(list: &[Candidate], top: Option<(u32, i32)>) -> Option<Entity> {
    let top = top?;
    list.iter()
        .find(|c| c.key == Some(top) && !c.removed)
        .filter(|c| c.lays)
        .map(|c| c.entity)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A remote material lays the decal its model names, not white: Rock Armor's is rock_body.
    #[test]
    fn a_remote_material_lays_its_models_decal() {
        assert_eq!(decal_file("White.dds"), "white.dds");
        assert_eq!(decal_file("rock_body"), "rock_body.dds");
        assert_eq!(decal_file(""), "default_missing.dds");
    }

    /// An effect asset of a row whose CrustEffect is `crust`, its model with one node of crust hook `hook`.
    fn asset(crust: bool, hook: Option<u8>) -> EffectAsset {
        EffectAsset {
            emitters: Vec::new(),
            row: daolib_sys::EffectRow {
                crust,
                ..Default::default()
            },
            tint: None,
            effect: daolib_sys::Effect {
                items: vec![daolib_sys::EffectItem {
                    crust_hook: hook,
                    ..Default::default()
                }],
                ..Default::default()
            },
            phases: Default::default(),
            materials: Vec::new(),
            splat_materials: Vec::new(),
            meshes: Vec::new(),
        }
    }

    /// 0x0079ECB8: an effect not crust-attached (a row without CrustEffect, or a crust row whose model has no crust
    /// node) lays nothing, whatever remote material it has.
    #[test]
    fn an_effect_not_crust_attached_lays_nothing() {
        assert!(!crust_attached(&asset(false, Some(1))));
        assert!(!crust_attached(&asset(true, None)));
        assert!(!crust_attached(&asset(false, None)));
    }
}
