//! An effect's remote material on the figure it is a crust of (the Spirit of Valor's ghost, the level-up flash): the
//! top effect of each owner by priority lays its tint, falloff and alpha on the figure's character materials, and
//! takes them off when it is gone (0x0079F7A0, 0x00546350, 0x00546490).

use crate::render::vfx::asset::EffectAsset;
use crate::render::vfx::playing::VisualEffect;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::cell::Cell;
use std::collections::VecDeque;

/// An owner whose character materials carry an effect's remote material (`remote_materials`).
#[derive(Component)]
pub(crate) struct RemoteOn;

/// One remote material on a figure, whichever the crust attaches and the top effect's choice laid last (0x0079F7A0),
/// kept through its effect's cessation until something else is laid or the effect is gone. A crust effect's remote
/// material on the figure it is a crust of (the Spirit of Valor's ghost, 3007): the engine lays it on every material of
/// the target that takes it, in the creature's own pass (0x00546350, 0x004F8F50; lib-agent-2's ghost-remote note,
/// 2026-10-20), and takes it off when the effect is gone (0x00546490). Here its two vectors are set on the figure's
/// character materials while the effect plays, and put back to none after: on each mesh, the one bound, its own, and,
/// for a mesh the camera has faded, the one it had before the fade (#237: the level-up flash's light gave the hero's
/// meshes copies for its 5 s, and the reset reached only those, so the materials they got back stayed red). The
/// holders' choices are read over the rules by [`remote_choices`].
pub(crate) fn remote_materials(
    In(choices): In<RemoteChoices>,
    mut commands: Commands,
    mut state: Local<RemoteState>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    children: Query<&Children>,
    handles: Query<&MeshMaterial3d<crate::render::material::character::DaoCharacter>>,
    paths: Query<&crate::render::render_path::PathMaterials>,
    marked: Query<Entity, With<RemoteOn>>,
    mut materials: ResMut<Assets<crate::render::material::character::DaoCharacter>>,
    mut character_lights: Option<ResMut<crate::render::material::character::CharacterLights>>,
    install: Res<crate::world::level::Install>,
    defaults: Res<crate::render::material::DefaultTextures>,
    mut images: ResMut<Assets<Image>>,
    mut picture_stats: ResMut<crate::world::level::pictures::PictureStats>,
) {
    let RemoteState {
        laid,
        wanted,
        decals,
        descendants,
    } = &mut *state;
    // Whether any material of the owner takes a remote material's decal (`mml_tRMPDecal`, 0x004FF330): every character
    // material does, as `set` below lays it on each.
    let mut lay = |laid: &mut HashMap<Entity, Entity>, owner: Entity, effect: Entity| {
        let takes_decal = owner_nodes(&children, descendants, owner).any(|e| {
            handles.contains(e)
                || paths
                    .get(e)
                    .is_ok_and(|p| matches!(p.vanilla, crate::render::render_path::Vanilla::Character(_)))
        });
        let mut slot = laid.get(&owner).copied();
        if paragon_core::rendering::remote_material::apply_remote_material(&mut slot, Some(effect), takes_decal) {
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
    for &RemoteUpdate {
        entity,
        attached,
        removed,
        ..
    } in &choices.updates
    {
        let Ok((_, mut e)) = effects.get_mut(entity) else {
            continue;
        };
        let owner = e.owner;
        // The crust attach lays its material (0x0054D860, slot 7: 0x00568C90). Then the selection on apply
        // (0x007A00A0, flag set) may lay one of strictly higher priority.
        if !e.remote_attached {
            e.remote_attached = true;
            let dependents = crust_attached(&e.asset).then_some(paragon_core::rendering::remote_material::Dependent {
                object_attach: true,
                child: entity,
            });
            if let Some((owner, child)) =
                paragon_core::rendering::remote_material::on_attached(Some(owner), Some(entity))
                && let Some(effect) = paragon_core::rendering::remote_material::on_object_attached(
                    Some(&child),
                    e.remote.map(|_| child),
                    dependents.as_slice(),
                )
            {
                lay(laid, owner, effect);
            }
        }
        // On removal (0x007A0150, flag clear) the selection starts from a baseline of zero.
        if e.removed && !e.remote_removed {
            e.remote_removed = true;
        }
        for chosen in [attached, removed].into_iter().flatten() {
            if let Some(effect) = apply_remote_material(&effects, chosen) {
                lay(laid, owner, effect);
            }
        }
    }
    let remote_of = |effect| {
        effects
            .get(effect)
            .ok()
            .and_then(|(_, e)| Some((e.remote?, e.asset.as_ref())))
    };
    wanted.retain(|owner, _| laid.get(owner).is_some_and(|&effect| remote_of(effect).is_some()));
    for (&owner, &effect) in &*laid {
        let Some((remote, asset)) = remote_of(effect) else {
            continue;
        };
        let file = asset.remote_decal_file();
        let decal = if let Some(cached) = decals.get(file) {
            cached.clone()
        } else {
            let loaded = match picture_stats.load_image(
                &install.0,
                &mut images,
                file,
                true,
                crate::render::state::Sampler::LINEAR_WRAP,
            ) {
                Ok(decal) => decal,
                Err(e) => {
                    warn!("remote material decal {file}: {e}");
                    defaults.white.clone()
                }
            };
            decals.insert(file.to_owned(), loaded.clone());
            loaded
        };
        // The effect's own colour (RM.owner + 0x2D4, VfxObject::SetTint 0x007E9C70), or white where none is set.
        let rmp = crate::render::material::character::provide_remote_material_params(Some(&remote), asset.tint);
        let current = wanted.entry(owner).or_insert_with(|| (rmp, decal.clone()));
        current.0 = rmp;
        if current.1 != decal {
            current.1 = decal;
        }
    }
    let mut set = |owner: Entity, rmp: [Vec4; 2], decal: &Handle<Image>| {
        for e in owner_nodes(&children, descendants, owner) {
            let bound = handles.get(e).ok().map(|h| &h.0);
            let path = paths.get(e).ok().and_then(|p| match &p.vanilla {
                crate::render::render_path::Vanilla::Character(h) => Some(h),
                _ => None,
            });
            let before = paths.get(e).ok().and_then(|p| p.original_character());
            for handle in bound.into_iter().chain(path).chain(before) {
                let Some(existing) = materials.get(handle) else {
                    continue;
                };
                let rmp_changed = existing.params.rmp != rmp;
                let decal_changed = existing.remote_decal != *decal;
                if !rmp_changed && !decal_changed {
                    continue;
                }
                if decal_changed {
                    if let Some(mut m) = materials.get_mut(handle) {
                        m.params.rmp = rmp;
                        m.remote_decal = decal.clone();
                    }
                    if let Some(lights) = character_lights.as_deref_mut() {
                        lights.update_remote(handle.id(), rmp);
                    }
                } else {
                    if let Some(lights) = character_lights.as_deref_mut() {
                        lights.update_remote(handle.id(), rmp);
                        if let Some(m) = materials.bypass_change_detection().get_mut_untracked(handle) {
                            m.params.rmp = rmp;
                        }
                    } else if let Some(mut m) = materials.get_mut(handle) {
                        m.params.rmp = rmp;
                    }
                }
            }
        }
    };
    for (&owner, (rmp, decal)) in &*wanted {
        set(owner, *rmp, decal);
        if !marked.contains(owner) {
            commands.entity(owner).try_insert(RemoteOn);
        }
    }
    let mut none = None;
    for owner in &marked {
        if !wanted.contains_key(&owner) {
            let cleared = none
                .get_or_insert_with(|| crate::render::material::character::provide_remote_material_params(None, None));
            set(owner, *cleared, &defaults.white);
            commands.entity(owner).try_remove::<RemoteOn>();
        }
    }
}

#[derive(Default)]
pub(crate) struct RemoteState {
    laid: HashMap<Entity, Entity>,
    wanted: HashMap<Entity, ([Vec4; 2], Handle<Image>)>,
    decals: HashMap<String, Handle<Image>>,
    descendants: VecDeque<Entity>,
}

fn owner_nodes<'a>(
    children: &'a Query<&Children>,
    queue: &'a mut VecDeque<Entity>,
    owner: Entity,
) -> impl Iterator<Item = Entity> + 'a {
    queue.clear();
    queue.push_back(owner);
    std::iter::from_fn(move || {
        let entity = queue.pop_front()?;
        if let Ok(below) = children.get(entity) {
            queue.extend(below.iter());
        }
        Some(entity)
    })
}

/// The effects asking for attachment or removal this frame, with their holders' choices.
pub(crate) struct RemoteChoices {
    updates: Vec<RemoteUpdate>,
}

thread_local! {
    // The pipe passes ownership of this buffer to the renderer on the same thread.
    static REMOTE_UPDATES: Cell<Vec<RemoteUpdate>> = const { Cell::new(Vec::new()) };
}

impl Drop for RemoteChoices {
    fn drop(&mut self) {
        self.updates.clear();
        REMOTE_UPDATES.set(std::mem::take(&mut self.updates));
    }
}

struct RemoteUpdate {
    entity: Entity,
    sort: (i32, usize),
    attached: Option<(u32, i32)>,
    removed: Option<(u32, i32)>,
}

/// The holder's choice (core's `covering_visual`, 0x0079F7A0) for each effect [`remote_materials`] will ask it for,
/// read over the rules: of the effect of its key, its flag `applying` at the attach and clear at the removal; an effect
/// its holder no longer lists is not applied.
pub(crate) fn remote_choices(
    table: Res<paragon_core::world::state::object_table::Objects>,
    holders: Query<&paragon_core::world::state::effects_holder::Effects>,
    effects: Query<(Entity, &VisualEffect)>,
    install: Res<crate::world::level::Install>,
) -> RemoteChoices {
    use paragon_core::game::effects::EffectData;

    // ApplyVisualEffect stores the named row in engine int 2, even before the visual is made.
    const VISUAL_ROW: usize = 2;
    let data = crate::scripting::install_data::InstallData::new(&install.0, None);
    let row_of = |effect: &EffectData| effect.engine.ints().get(VISUAL_ROW).copied().unwrap_or_default();
    let choose = |(holder, id): (u32, i32), applying: bool| {
        let effects = holders.get(table.entity(holder)?).ok()?;
        let effect = effects.valid_of(id);
        let priority = |row| paragon_core::rendering::emitter::get_row_priority(&data, row as u32);
        let mut best = if applying { priority(row_of(effect?)) } else { 0 };
        let exclude = effect.filter(|_| !applying).map(|effect| effect.id);
        let mut top = None;
        for effect in effects.valid().filter(|effect| Some(effect.id) != exclude) {
            let row = row_of(effect);
            if row != 0 {
                let value = priority(row);
                if value > best {
                    best = value;
                    top = Some(effect);
                }
            }
        }
        top.filter(|effect| effect.visual.is_made())
            .map(|effect| (holder, effect.id))
    };
    let mut updates = REMOTE_UPDATES.take();
    for (order, (entity, e)) in effects.iter().enumerate() {
        let attached = !e.remote_attached;
        let removed = e.removed && !e.remote_removed;
        if attached || removed {
            updates.push(RemoteUpdate {
                entity,
                // Equal effect ids were handled in query order.
                sort: (e.key.map_or(i32::MAX, |k| k.1), order),
                attached: e.key.filter(|_| attached).and_then(|key| choose(key, true)),
                removed: e.key.filter(|_| removed).and_then(|key| choose(key, false)),
            });
        }
    }
    updates.sort_unstable_by_key(|update| update.sort);
    RemoteChoices { updates }
}

/// Whether an effect's attach is a crust's (0x0079D690: the row's CrustEffect and a crust map in its model; effect
/// +0x440). Asked only of an effect made or about to be made on an owner drawn, so the owner, its model and the
/// effect's object are there (the starts skip an owner not drawn before they ask), and the model itself is the caller's
/// entity.
pub(crate) fn crust_attached(asset: &EffectAsset) -> bool {
    let crust_map = asset.row.crust && asset.effect.items.iter().any(|i| i.crust_hook.is_some());
    paragon_core::rendering::visual_effect::placement::attach_to_owner_model(
        Some(Some(())),
        None,
        true,
        asset.row.crust,
        crust_map,
    )
    .is_some_and(|a| a.crust_bound())
}

/// `VfxManager::ApplyRemoteMaterial` (0x0079ECA0) on the top effect `SelectTopEffectVisual` (0x0079F7A0) chose, by its
/// key: the visual playing for it (not one already taken off) is the effect whose material the owner lays (the object's
/// 0x00546350) if it is crust-attached with one (0x0079ECB8); none chosen, or one that does not lay, gives none and
/// leaves the material laid as it is.
fn apply_remote_material(effects: &Query<(Entity, &mut VisualEffect)>, top: (u32, i32)) -> Option<Entity> {
    effects
        .iter()
        .find(|(_, e)| e.key == Some(top) && !e.removed)
        .filter(|(_, e)| e.remote.is_some() && crust_attached(&e.asset))
        .map(|(entity, _)| entity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::rendering::emitter::decal_file;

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
            row: paragon_assets::EffectRow {
                crust,
                ..Default::default()
            },
            effect: paragon_assets::Effect {
                items: vec![paragon_assets::EffectItem {
                    crust_hook: hook,
                    ..Default::default()
                }],
                ..Default::default()
            },
            ..Default::default()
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

    /// `ProvideRemoteMaterialParams` (0x004F8F50): a tinted crust effect (such as Threaten 90281, `fxa_glow_blue_c`
    /// with `Tint = 0xFFFF0000`) multiplies `asset.tint` into `mml_vRMPSettings[0]` and writes it to both the active
    /// private clone and the underlying original character handle when glow/fade overrides are active.
    #[test]
    fn tinted_crust_effect_applies_effect_tint_and_reaches_original_behind_glow() {
        use crate::render::glow::{PartTintUpdate, apply_part_tint};
        use crate::render::material::{
            DefaultTextures,
            character::{DaoCharacter, DaoCharacterParams},
            static_mesh::{DaoStatic, StaticInstances},
        };
        use crate::render::render_path::{PathMaterials, Vanilla};
        use crate::render::state::Draw;
        use crate::world::level::{Install, pictures::PictureStats};
        use bevy::ecs::system::RunSystemOnce;
        use std::sync::Arc;

        let mut world = World::new();
        world.init_resource::<Assets<DaoStatic>>();
        world.init_resource::<Assets<DaoCharacter>>();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<StaticInstances>();
        world.init_resource::<PictureStats>();
        let index =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-remote-install"), None, None)
                .unwrap();
        world.insert_resource(Install(Arc::new(index)));
        let white = world.resource_mut::<Assets<Image>>().add(Image::default());
        world.insert_resource(DefaultTextures {
            black: white.clone(),
            black_zero: white.clone(),
            gray50: white.clone(),
            white: white.clone(),
            flat_normal: white.clone(),
            specular_mask: white.clone(),
            black_cube: white.clone(),
            missing: white.clone(),
            gore: white,
        });

        let original = world.resource_mut::<Assets<DaoCharacter>>().add(DaoCharacter {
            origin: None,
            params: DaoCharacterParams::default(),
            decal: default(),
            tint_mask: default(),
            normal_map: default(),
            specular_mask: default(),
            noise: default(),
            reflection: default(),
            emissive: default(),
            emotions_mask0: default(),
            emotions_mask1: default(),
            emotions_normal: default(),
            age_normal: default(),
            brow_stubble: default(),
            brow_stubble_normal: default(),
            gore: default(),
            remote_decal: default(),
            state: Draw::opaque(),
            order: 0.0,
            orders: default(),
            after_opaque: false,
        });
        let owner = world.spawn_empty().id();
        let mesh = world
            .spawn((
                ChildOf(owner),
                PathMaterials::new(Vanilla::Character(original.clone()), None),
            ))
            .id();

        // Activate glow on the mesh so `PathMaterials` switches to a private clone while `original` sits underneath.
        world
            .run_system_once(
                move |mut meshes: Query<&mut PathMaterials>,
                      mut instances: ResMut<StaticInstances>,
                      mut statics: ResMut<Assets<DaoStatic>>,
                      mut characters: ResMut<Assets<DaoCharacter>>| {
                    let mut pm = meshes.get_mut(mesh).unwrap();
                    apply_part_tint(
                        &mut pm,
                        &mut instances,
                        &mut statics,
                        &mut characters,
                        PartTintUpdate::Glow(Vec3::new(0.47, 0.39, 0.2)),
                    );
                },
            )
            .unwrap();
        let glow_clone = match &world.get::<PathMaterials>(mesh).unwrap().vanilla {
            Vanilla::Character(h) => h.clone(),
            _ => panic!("expected character material"),
        };
        assert_ne!(glow_clone, original);

        // Spawn Threaten-like crust effect: white remote material tint + pure red row tint (0xFFFF0000).
        let mut threaten = asset(true, Some(1));
        threaten.tint = Some(Vec4::new(1.0, 0.0, 0.0, 1.0));
        threaten.effect.remote_material = Some(paragon_assets::RemoteMaterial {
            tint: [1.0, 1.0, 1.0, 1.0],
            falloff: 0.6,
            invert: false,
            alpha: 1.0,
        });
        let life = crate::render::vfx::playing::life_of(&threaten, false);
        let effect_entity = world
            .spawn(VisualEffect::new(Arc::new(threaten), life, owner, owner))
            .id();

        let sys = world.register_system(remote_materials);
        world
            .run_system_with(
                sys,
                RemoteChoices {
                    updates: vec![RemoteUpdate {
                        entity: effect_entity,
                        sort: (0, 0),
                        attached: None,
                        removed: None,
                    }],
                },
            )
            .unwrap();

        let expected = [Vec4::new(1.0, 0.0, 0.0, 1.0), Vec4::new(1.0, 0.6, 0.0, 1.0)];
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&glow_clone)
                .unwrap()
                .params
                .rmp,
            expected,
            "active glow clone must receive Threaten's red tint"
        );
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&original)
                .unwrap()
                .params
                .rmp,
            expected,
            "underlying original handle must also receive Threaten's red tint"
        );

        // Despawn effect and verify remote material clears on both active clone and underlying original.
        world.entity_mut(effect_entity).despawn();
        world
            .run_system_with(sys, RemoteChoices { updates: Vec::new() })
            .unwrap();
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&glow_clone)
                .unwrap()
                .params
                .rmp[1]
                .x,
            0.0
        );
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&original)
                .unwrap()
                .params
                .rmp[1]
                .x,
            0.0
        );
    }
}
