//! An effect's remote material on the figure it is a crust of (the Spirit of Valor's ghost, the level-up flash): the
//! top effect of each owner by priority lays its tint, falloff and alpha on the figure's character materials, and
//! takes them off when it is gone (0x0079F7A0, 0x00546350, 0x00546490).

use crate::render::vfx::asset::EffectAsset;
use crate::render::vfx::playing::VisualEffect;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// An owner whose character materials carry an effect's remote material (`remote_materials`).
#[derive(Component)]
pub(crate) struct RemoteOn;

/// One remote material on a figure, whichever the crust attaches and the top effect's choice laid last (0x0079F7A0), kept
/// through its effect's cessation until something else is laid or the effect is gone. A crust effect's remote material
/// on the figure it is a crust of (the Spirit of Valor's ghost, 3007): the engine
/// lays it on every material of the target that takes it, in the creature's own pass (0x00546350, 0x004F8F50; lib-agent-2's
/// ghost-remote note, 2026-10-20), and takes it off when the effect is gone (0x00546490). Here its two vectors are
/// set on the figure's character materials while the effect plays, and put back to none after: on each mesh, the one
/// bound, its own (which a mesh lit by an effect's light, `light_meshes`, gets back when the light goes)
/// and, for a mesh the camera has faded, the one it had before the fade (#237: the level-up flash's light gave the
/// hero's meshes copies for its 5 s, and the reset reached only those, so the materials they got back stayed red).
pub(crate) fn remote_materials(
    mut commands: Commands,
    mut laid: Local<HashMap<Entity, Entity>>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    children: Query<&Children>,
    handles: Query<&MeshMaterial3d<crate::render::material::DaoCharacter>>,
    paths: Query<&crate::render::render_path::PathMaterials>,
    faded: Query<&crate::render::material_fade::CameraFaded>,
    marked: Query<Entity, With<RemoteOn>>,
    mut materials: ResMut<Assets<crate::render::material::DaoCharacter>>,
    install: Res<crate::world::level::Install>,
    defaults: Res<crate::render::material::DefaultTextures>,
    mut images: ResMut<Assets<Image>>,
    mut decals: Local<HashMap<String, Handle<Image>>>,
) {
    // The holder's effects in its list's order (ids rise as they are applied).
    let mut list: Vec<Candidate> = effects
        .iter()
        .map(|(entity, e)| Candidate {
            entity,
            owner: e.owner,
            id: e.key.map_or(i32::MAX, |k| k.1),
            held: e.key.is_some() && !e.removed,
            priority: e.asset.priority,
            lays: crust_attached(&e.asset) && e.remote.is_some(),
        })
        .collect();
    list.sort_by_key(|c| c.id);
    // An effect gone takes its material off, if it is the one laid (0x00546490); nothing is chosen then.
    // Here an owner's slot holds the effect whose material is laid, and the materials are put back below.
    laid.retain(|_, effect| {
        let gone = (!effects.contains(*effect)).then_some(*effect);
        let mut slot = Some(*effect);
        paragon_core::scene_object::remove_remote_material(&mut slot, gone.as_ref());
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
            let dependents = crust_attached(&e.asset).then_some(paragon_core::scene_object::Dependent {
                object_attach: true,
                child: c.entity,
            });
            if let Some((owner, child)) = paragon_core::scene_object::on_attached(Some(c.owner), Some(c.entity))
                && let Some(effect) = paragon_core::scene_object::on_object_attached(
                    Some(&child),
                    e.remote.map(|_| child),
                    dependents.as_slice(),
                )
            {
                laid.insert(owner, effect);
            }
            if e.key.is_some() {
                select_top_effect_visual(&list, c.owner, c.priority, &mut laid);
            }
        }
        // Its removal's selection (0x007A0150: flag clear) chooses among the others from a baseline of 0.
        if e.removed && !e.remote_removed {
            e.remote_removed = true;
            select_top_effect_visual(&list, c.owner, 0, &mut laid);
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
            .or_insert_with(|| match crate::world::level::read_image(&install.0, &file, false) {
                Ok(image) => images.add(image),
                Err(e) => {
                    warn!("remote material decal {file}: {e}");
                    defaults.white.clone()
                }
            })
            .clone();
        // The effect's own colour (RM.owner + 0x2D4) is taken as white, its default.
        wanted.insert(
            owner,
            (
                crate::render::material::provide_remote_material_params(Some(&r), None),
                decal,
            ),
        );
    }
    let none = (
        crate::render::material::provide_remote_material_params(None, None),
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

/// The file of a remote material's decal: the model's `MMHRemoteMaterialDecalName`, which `ApplyRemoteMaterial`
/// (0x00546350) sets as the figure's materials' `mml_tRMPDecal` (`SetTextureParameter`): White.dds for most models,
/// rock_body for Rock Armor's fxa_crt_pet_c, whose figure Paragon drew white for a decal taken as white. A model that
/// names none gives an empty name, taken as default_missing.dds. INFERRED (#169): that an empty name is looked up like
/// any other; no model of the install is known to have the Tint field and no name.
pub(crate) fn decal_file(name: &str) -> String {
    let name = name.trim().to_ascii_lowercase();
    match name.as_str() {
        "" => "default_missing.dds".to_owned(),
        n if n.ends_with(".dds") => name,
        _ => format!("{name}.dds"),
    }
}

/// An effect as the top effect's choice sees it.
#[derive(Clone, Copy)]
struct Candidate {
    entity: Entity,
    owner: Entity,
    id: i32,
    /// On its holder's list with its visual.
    held: bool,
    priority: i32,
    /// Crust-attached with a remote material: the only kind 0x0079ECA0 and slot 79 (0x00549970) lay.
    lays: bool,
}

/// Whether an effect's attach is a crust's (0x0079D690: the row's CrustEffect and a crust map in its model; effect +0x440).
pub(super) fn crust_attached(asset: &EffectAsset) -> bool {
    asset.row.crust && asset.effect.items.iter().any(|i| i.crust_hook.is_some())
}

/// `SelectTopEffectVisual` (0x0079F7A0): of the holder's effects, the highest Priority strictly above `baseline`, the
/// first of equals (`jle` 0x0079F8BD); it lays its material if it has one.
fn select_top_effect_visual(list: &[Candidate], owner: Entity, baseline: i32, laid: &mut HashMap<Entity, Entity>) {
    let mut top: Option<&Candidate> = None;
    let mut best = baseline;
    for c in list.iter().filter(|c| c.owner == owner && c.held) {
        if c.priority > best {
            best = c.priority;
            top = Some(c);
        }
    }
    if let Some(c) = top.filter(|c| c.lays) {
        laid.insert(owner, c.entity);
    }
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

    /// The top effect: strictly above the baseline, the first of equals; a winner with no material lays nothing.
    #[test]
    fn the_top_effect_is_the_first_of_the_highest() {
        let mut world = World::new();
        let (owner, a, b, c, d) = (
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
        );
        let candidate = |entity, priority, lays| Candidate {
            entity,
            owner,
            id: 0,
            held: true,
            priority,
            lays,
        };
        let list = [candidate(a, 500, true), candidate(b, 500, true), candidate(c, 0, true)];
        let mut laid = HashMap::new();
        select_top_effect_visual(&list, owner, 0, &mut laid);
        assert_eq!(laid.get(&owner), Some(&a));
        // Applied with its own Priority as the baseline, an equal does not replace the one laid.
        laid.insert(owner, b);
        select_top_effect_visual(&list, owner, 500, &mut laid);
        assert_eq!(laid.get(&owner), Some(&b));
        // A Priority of 0 never wins from the baseline of 0.
        let mut alone = HashMap::new();
        select_top_effect_visual(&[candidate(c, 0, true)], owner, 0, &mut alone);
        assert!(alone.is_empty());
        // The highest lays nothing without a material, and the one laid stays.
        laid.insert(owner, a);
        select_top_effect_visual(
            &[candidate(a, 100, true), candidate(d, 900, false)],
            owner,
            0,
            &mut laid,
        );
        assert_eq!(laid.get(&owner), Some(&a));
    }

    /// An effect asset of a row whose CrustEffect is `crust`, its model with one node of crust hook `hook`.
    fn asset(crust: bool, hook: Option<u8>) -> EffectAsset {
        EffectAsset {
            row: daolib_sys::EffectRow {
                crust,
                ..Default::default()
            },
            priority: 0,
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

    /// `VfxManager::ApplyRemoteMaterial` 0x0079ECA0: a crust-attached effect (+0x440) the top effect's choice picks has
    /// its owner told of it (slot 79, 0x00549970), which lays its remote material: no Priority test of its own, so it
    /// replaces the one laid.
    #[test]
    fn a_crust_attached_top_effect_lays_its_material() {
        assert!(crust_attached(&asset(true, Some(1))));
        let mut world = World::new();
        let (owner, before, top) = (
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
        );
        let list = [Candidate {
            entity: top,
            owner,
            id: 0,
            held: true,
            priority: 1,
            lays: true,
        }];
        let mut laid = HashMap::new();
        laid.insert(owner, before);
        select_top_effect_visual(&list, owner, 0, &mut laid);
        assert_eq!(laid.get(&owner), Some(&top));
    }

    /// 0x0079ECB8: an effect not crust-attached (a row without CrustEffect, or a crust row whose model has no crust
    /// node) lays nothing, whatever remote material it has.
    #[test]
    fn an_effect_not_crust_attached_lays_nothing() {
        assert!(!crust_attached(&asset(false, Some(1))));
        assert!(!crust_attached(&asset(true, None)));
        assert!(!crust_attached(&asset(false, None)));
    }

    /// 0x0079ECB4: no effect found, nothing laid: a choice for an owner with no effect of its own (another owner's
    /// does not count) leaves what is laid as it is.
    #[test]
    fn no_effect_of_the_owner_lays_nothing() {
        let mut world = World::new();
        let (owner, other, laid_one, others) = (
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
        );
        let list = [Candidate {
            entity: others,
            owner: other,
            id: 0,
            held: true,
            priority: 9,
            lays: true,
        }];
        let mut laid = HashMap::new();
        select_top_effect_visual(&list, owner, 0, &mut laid);
        assert!(laid.is_empty());
        laid.insert(owner, laid_one);
        select_top_effect_visual(&list, owner, 0, &mut laid);
        assert_eq!(laid.get(&owner), Some(&laid_one));
    }

    /// A choice whose only effect is `held: false` leaves the material laid as it is, and lays none where none is.
    fn unheld_lays_nothing() {
        let mut world = World::new();
        let (owner, laid_one, effect) = (
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
        );
        let list = [Candidate {
            entity: effect,
            owner,
            id: 0,
            held: false,
            priority: 9,
            lays: true,
        }];
        let mut laid = HashMap::new();
        select_top_effect_visual(&list, owner, 0, &mut laid);
        assert!(laid.is_empty());
        laid.insert(owner, laid_one);
        select_top_effect_visual(&list, owner, 0, &mut laid);
        assert_eq!(laid.get(&owner), Some(&laid_one));
    }

    /// 0x0079ECD6: an effect whose owner object is gone lays nothing. Here an owner destroyed has its effects marked
    /// removed (`start_effects`, 0x0079EC20), which takes them off the holder's list (`held` false).
    #[test]
    fn an_effect_whose_owner_is_gone_lays_nothing() {
        unheld_lays_nothing();
    }

    /// 0x0079ECF4–0x0079ECFA: an effect without its graphics object lays nothing. Here an effect with no picture on its
    /// holder (no key, or its visual taken off) is not `held`.
    #[test]
    fn an_effect_without_its_graphics_lays_nothing() {
        unheld_lays_nothing();
    }

    /// SelectTopEffectVisual (0x0079F7A0) calls 0x0079ECA0 for the top effect it chooses: a top that is not
    /// crust-attached with a remote material lays nothing, and the material laid stays; a lower one that would lay is not
    /// chosen in its stead.
    #[test]
    fn a_top_effect_that_does_not_lay_keeps_the_laid_material() {
        let mut world = World::new();
        let (owner, laid_one, top, lower) = (
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
        );
        let candidate = |entity, priority, lays| Candidate {
            entity,
            owner,
            id: 0,
            held: true,
            priority,
            lays,
        };
        let list = [candidate(lower, 1, true), candidate(top, 2, false)];
        let mut laid = HashMap::new();
        laid.insert(owner, laid_one);
        select_top_effect_visual(&list, owner, 0, &mut laid);
        assert_eq!(laid.get(&owner), Some(&laid_one));
    }
}
