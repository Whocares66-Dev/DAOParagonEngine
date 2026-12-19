//! An effect's remote material on the figure it is a crust of (the Spirit of Valor's ghost, the level-up flash): the
//! top effect of each owner by priority lays its tint, falloff and alpha on the figure's character materials, and
//! takes them off when it is gone (0x0079F7A0, 0x00546350, 0x00546490).

use crate::render::vfx::asset::EffectAsset;
use crate::render::vfx::playing::VisualEffect;
use bevy::prelude::*;
use std::cell::Cell;
use std::collections::VecDeque;

/// An owner whose character materials carry an effect's remote material (`remote_materials`).
#[derive(Component, PartialEq)]
#[component(storage = "SparseSet")]
pub(crate) struct RemoteOn {
    effect: Entity,
    params: [Vec4; 2],
    decal: Handle<Image>,
}

/// One remote material on a figure, whichever the crust attaches and the top effect's choice laid last (0x0079F7A0),
/// kept through its effect's cessation until something else is laid or the effect is gone. A crust effect's remote
/// material on the figure it is a crust of (the Spirit of Valor's ghost, 3007): the engine lays it on every material of
/// the target that takes it, in the creature's own pass (0x00546350, 0x004F8F50; lib-agent-2's ghost-remote note,
/// 2026-10-20), and takes it off when the effect is gone (0x00546490). Here its two vectors are set on the figure's
/// character materials while the effect plays, and put back to none after: on each mesh, the one bound, its own, and,
/// for a mesh the camera has faded, the one it had before the fade (#237: the level-up flash's light gave the hero's
/// meshes copies for its 5 s, and the reset reached only those, so the materials they got back stayed red). The
/// holders' choices are read over the rules by [`remote_choices`].
/// `Object::ApplyRemoteMaterial` (0x00546350) skips materials that do not declare `mml_tRMPDecal`. Every character
/// material family declares `mml_tRMPDecal` except `Cloth.mat` (`CLOTH_VARIANT`).
fn accepts_remote_material(material: &crate::render::material::character::DaoCharacter) -> bool {
    material.params.variant.x != f32::from(paragon_core::rendering::material_instance::CLOTH_VARIANT)
}

pub(crate) fn remote_materials(
    In(choices): In<RemoteChoices>,
    mut commands: Commands,
    mut state: Local<RemoteState>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    children: Query<&Children>,
    weapon_holders: Query<(), With<crate::creature::model_parts::WeaponHolder>>,
    handles: Query<&MeshMaterial3d<crate::render::material::character::DaoCharacter>>,
    paths: Query<&crate::render::render_path::PathMaterials>,
    mut marked: Query<(Entity, &mut RemoteOn)>,
    mut materials: ResMut<Assets<crate::render::material::character::DaoCharacter>>,
    mut character_lights: Option<ResMut<crate::render::material::character::CharacterLights>>,
    install: Res<crate::world::level::Install>,
    defaults: Res<crate::render::material::DefaultTextures>,
    mut images: ResMut<Assets<Image>>,
    mut picture_stats: ResMut<crate::world::level::pictures::PictureStats>,
) {
    let RemoteState { winners, descendants } = &mut *state;
    // Whether any material of the owner takes a remote material's decal (`mml_tRMPDecal`, 0x004FF330): every character
    // material except `Cloth.mat` does, excluding equipped weapons (`WeaponHolder`, separate `Object`s in vanilla).
    let mut lay = |owner: Entity, effect: Entity| {
        let takes_decal = owner_nodes(&children, &weapon_holders, descendants, owner).any(|e| {
            let bound_ok = handles
                .get(e)
                .is_ok_and(|h| materials.get(&h.0).is_none_or(accepts_remote_material));
            let path_ok = paths.get(e).is_ok_and(|p| match &p.vanilla {
                crate::render::render_path::Vanilla::Character(h) => {
                    materials.get(h).is_none_or(accepts_remote_material)
                }
                _ => false,
            });
            bound_ok || path_ok
        });
        let mut slot = winners.get(&owner).copied();
        if paragon_core::rendering::remote_material::apply_remote_material(&mut slot, Some(effect), takes_decal) {
            winners.insert(owner, effect);
        }
    };
    // Only successful applications compete. The last one in DAO order wins, even for
    // a new owner whose component won't be visible until commands are flushed.
    for &RemoteUpdate { attached, chosen, .. } in &choices.updates {
        // The crust attach lays its material (0x0054D860, slot 7: 0x00568C90). Then the selection on apply
        // (0x007A00A0, flag set) may lay one of strictly higher priority.
        if let Some(entity) = attached
            && let Ok((_, mut e)) = effects.get_mut(entity)
        {
            e.remote_attached = true;
            let dependents = crust_attached(&e.asset).then_some(paragon_core::rendering::remote_material::Dependent {
                object_attach: true,
                child: entity,
            });
            if let Some((owner, child)) =
                paragon_core::rendering::remote_material::on_attached(Some(e.owner), Some(entity))
                && let Some(effect) = paragon_core::rendering::remote_material::on_object_attached(
                    Some(&child),
                    e.remote.map(|_| child),
                    dependents.as_slice(),
                )
            {
                lay(owner, effect);
            }
        }
        if let Some((effect, owner)) = chosen.and_then(|top| apply_remote_material(&effects, top)) {
            lay(owner, effect);
        }
    }
    let mut resolve = |effect| {
        let (_, visual) = effects.get(effect).ok()?;
        let remote = visual.remote?;
        let asset = visual.asset.as_ref();
        let decal = asset.remote_decal.get_or_init(|| {
            let Some(file) = paragon_core::rendering::emitter::decal_file(&asset.effect.remote_decal) else {
                // Empty `MMHRemoteMaterialDecalName` binds a blank/unbound texture (`TextureManager::Load`
                // TextureManager.cpp:617-622), not `default_missing.dds`.
                return defaults.black.clone();
            };
            match picture_stats.load_image(
                &install.0,
                &mut images,
                &file,
                false,
                crate::render::state::Sampler::LINEAR_WRAP,
            ) {
                Ok(decal) => decal,
                Err(e) => {
                    warn!("remote material decal {file}: {e}");
                    defaults.white.clone()
                }
            }
        });
        // The effect's own colour (RM.owner + 0x2D4, VfxObject::SetTint 0x007E9C70), or white where none is set.
        let rmp = crate::render::material::character::provide_remote_material_params(Some(&remote), asset.tint);
        Some(RemoteOn {
            effect,
            params: rmp,
            decal: decal.clone(),
        })
    };
    let mut set = |owner: Entity, rmp: [Vec4; 2], decal: &Handle<Image>| {
        for e in owner_nodes(&children, &weapon_holders, descendants, owner) {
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
                if !accepts_remote_material(existing) {
                    continue;
                }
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
    // Revisit descendants even with unchanged parameters. Figures and private material
    // copies may have changed since the previous frame.
    for (owner, mut current) in &mut marked {
        let effect = winners.remove(&owner).unwrap_or(current.effect);
        if let Some(applied) = resolve(effect) {
            current.set_if_neq(applied);
            set(owner, current.params, &current.decal);
        } else {
            // Only the loss of the selected effect clears the owner's materials. A surviving
            // selection from a removal above takes its place without an intermediate reset.
            let cleared = crate::render::material::character::provide_remote_material_params(None, None);
            set(owner, cleared, &defaults.white);
            commands.entity(owner).try_remove::<RemoteOn>();
        }
    }
    for (owner, effect) in winners.drain() {
        if let Some(applied) = resolve(effect) {
            set(owner, applied.params, &applied.decal);
            commands.entity(owner).try_insert(applied);
        }
    }
}

#[derive(Default)]
pub(crate) struct RemoteState {
    /// Scratch for this frame's attachment/removal arbitration only.
    winners: bevy::ecs::entity::EntityHashMap<Entity>,
    descendants: VecDeque<Entity>,
}

fn owner_nodes<'a>(
    children: &'a Query<&Children>,
    weapon_holders: &'a Query<(), With<crate::creature::model_parts::WeaponHolder>>,
    queue: &'a mut VecDeque<Entity>,
    owner: Entity,
) -> impl Iterator<Item = Entity> + 'a {
    queue.clear();
    queue.push_back(owner);
    std::iter::from_fn(move || {
        let entity = queue.pop_front()?;
        if let Ok(below) = children.get(entity) {
            // Equipped weapons/shields are distinct `GraphicsStructures::Object` instances in vanilla (`Object::ApplyRemoteMaterial`
            // 0x00546350), so stop at strict-descendant `WeaponHolder` boundaries while still traversing when `owner`
            // itself is a `WeaponHolder` (weapon enchant VFX).
            queue.extend(below.iter().filter(|&child| !weapon_holders.contains(child)));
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
    /// A picture whose attach is seen now; none for a removal.
    attached: Option<Entity>,
    sort: (i32, usize),
    /// The holder's choice: at the attach with the flag set, at the removal with it clear.
    chosen: Option<(u32, i32)>,
}

/// The holder's choice (core's `covering_visual`, `SelectTopEffectVisual` 0x0079F7A0) for each effect
/// [`remote_materials`] will ask it for: at each picture's attach, its flag `applying` set (`ApplyVisualEffect`
/// 0x007A00A0; an effect its holder no longer lists is not applied); at each stop the rules order
/// (`RemoveVisualEffect` 0x007A0150, which chooses again at 0x007A0185 whether or not its picture outlives the stop),
/// clear.
pub(crate) fn remote_choices(
    table: Res<paragon_core::world::state::object_table::Objects>,
    holders: Query<&paragon_core::world::state::effects_holder::Effects>,
    mut told: MessageReader<paragon_core::game::effects::visuals::VisualOrder>,
    effects: Query<(Entity, &VisualEffect)>,
    install: Res<crate::world::level::Install>,
) -> RemoteChoices {
    use paragon_core::game::effects::visuals::{Order, VisualOrder};

    let data = crate::scripting::install_data::InstallData::new(&install.0, None);
    let choose = |(holder, id): (u32, i32), applying: bool| {
        let listed = &holders.get(table.entity(holder)?).ok()?.0;
        let effect = listed.valid_of(id);
        if applying && effect.is_none() {
            return None;
        }
        paragon_core::game::effects::covering_visual(&data, listed, effect, applying).map(|top| (holder, top))
    };
    let mut updates = REMOTE_UPDATES.take();
    for (order, (entity, e)) in effects.iter().enumerate().filter(|(_, (_, e))| !e.remote_attached) {
        updates.push(RemoteUpdate {
            attached: Some(entity),
            // Equal effect ids were handled in query order.
            sort: (e.key.map_or(i32::MAX, |k| k.1), order),
            chosen: e.key.and_then(|key| choose(key, true)),
        });
    }
    for told in told.read() {
        if let &VisualOrder::Visual(Order::Stop { holder, id, .. }) = told {
            updates.push(RemoteUpdate {
                attached: None,
                sort: (id, usize::MAX),
                chosen: choose((holder, id), false),
            });
        }
    }
    updates.sort_by_key(|update| update.sort);
    RemoteChoices { updates }
}

/// Whether an effect's attach is crust-bound (`VfxManager::AttachToOwnerModel` 0x0079D690: `entry->crustEffect != 0`
/// and `effectModel->IsCrustEffect()` slot 0x80 / `Object+0x278`, set by `ObjectBlueprint::InstantiateAsCrust`
/// 0x00567F80 for every `CrustEffect=1` row regardless of whether the `.mmh` contains `crst` nodes). Both are the row's
/// flag here; that the owner has a model to attach to is the start's test (`start/scene.rs`).
pub(crate) fn crust_attached(asset: &EffectAsset) -> bool {
    asset.row.crust
}

/// Whether a crust effect's model carries a `CrustHookMap` (`model->GetCrustMap() != 0`, checked separately by
/// `VfxManager::DuplicateAttachedEffects` 0x0079EF50, VfxManager.cpp:794-795).
pub(crate) fn has_crust_map(asset: &EffectAsset) -> bool {
    asset.row.crust && asset.effect.items.iter().any(|i| i.crust_hook.is_some())
}

/// `VfxManager::ApplyRemoteMaterial` (0x0079ECA0) on the top effect `SelectTopEffectVisual` (0x0079F7A0) chose, by its
/// key: the visual playing for it (not one already taken off) is the effect whose material its owner lays (the object's
/// 0x00546350) if it is crust-attached with one (0x0079ECB8); none chosen, or one that does not lay, gives none and
/// leaves the material laid as it is. The answer is the effect and its owner.
fn apply_remote_material(effects: &Query<(Entity, &mut VisualEffect)>, top: (u32, i32)) -> Option<(Entity, Entity)> {
    effects
        .iter()
        .find(|(_, e)| e.key == Some(top) && !e.removed)
        .filter(|(_, e)| e.remote.is_some() && crust_attached(&e.asset))
        .map(|(entity, e)| (entity, e.owner))
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::rendering::emitter::decal_file;

    /// A remote material lays the decal its model names, and leaves an empty name blank (`None`, not
    /// `default_missing.dds`, matching `TextureManager::Load` TextureManager.cpp:617-622).
    #[test]
    fn a_remote_material_lays_its_models_decal() {
        assert_eq!(decal_file("White.dds").as_deref(), Some("white.dds"));
        assert_eq!(decal_file("rock_body").as_deref(), Some("rock_body.dds"));
        assert_eq!(decal_file(""), None);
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

    /// 0x0079D690 & 0x00567F80: every `CrustEffect=1` row sets `Object::isCrustEffect` regardless of whether its `.mmh`
    /// has `crst` hook nodes (e.g. Level-Up VFX `30020..30023` and Shapeshift Conjure), whereas non-crust rows never
    /// attach as crusts. `has_crust_map` separately tracks `crst` hook presence for `DuplicateAttachedEffects`
    /// (0x0079EF50).
    #[test]
    fn crust_attached_matches_is_crust_effect_independently_of_crust_hooks() {
        assert!(!crust_attached(&asset(false, Some(1))));
        assert!(crust_attached(&asset(true, None)));
        assert!(crust_attached(&asset(true, Some(1))));
        assert!(!crust_attached(&asset(false, None)));
        assert!(!has_crust_map(&asset(true, None)));
        assert!(has_crust_map(&asset(true, Some(1))));
        assert!(!has_crust_map(&asset(false, Some(1))));
    }

    fn remote_world() -> World {
        use crate::render::material::{
            DefaultTextures,
            character::DaoCharacter,
            static_mesh::{DaoStatic, StaticInstances},
        };
        use crate::world::level::Install;
        use std::sync::Arc;
        let mut world = World::new();
        world.init_resource::<Assets<DaoStatic>>();
        world.init_resource::<Assets<DaoCharacter>>();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<StaticInstances>();
        world.init_resource::<crate::world::level::pictures::PictureStats>();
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

        world.init_resource::<paragon_core::world::state::object_table::Objects>();
        world.init_resource::<Messages<paragon_core::game::effects::visuals::VisualOrder>>();
        world
    }

    fn crust(owner: Entity, id: i32, alpha: f32) -> VisualEffect {
        let mut asset = asset(true, Some(1));
        asset.effect.remote_material = Some(paragon_assets::RemoteMaterial {
            tint: [1.0; 4],
            falloff: 0.6,
            invert: false,
            alpha,
        });
        let life = crate::render::vfx::playing::life_of(&asset, false);
        let mut effect = VisualEffect::new(asset.into(), life, owner, owner);
        effect.key = Some((7, id));
        effect
    }

    type CharacterMesh = MeshMaterial3d<crate::render::material::character::DaoCharacter>;

    #[test]
    fn reloaded_crust_uses_the_new_campaign_decal() {
        use crate::world::level::Install;

        let mut world = remote_world();
        let owner = world.spawn(CharacterMesh::default()).id();
        let sys = world.register_system(remote_choices.pipe(remote_materials));

        for gray in [17, 89] {
            // Each campaign supplies the same filename with a different one-pixel BGR texture.
            let mut dds = vec![0u8; 128];
            dds[..4].copy_from_slice(b"DDS ");
            dds[12] = 1;
            dds[16] = 1;
            dds[88] = 24;
            dds.extend([gray; 3]);
            world
                .resource::<Install>()
                .0
                .add_virtual_file("campaign", "rock_body.dds", dds);
            let mut effect = crust(owner, 1, 0.25);
            std::sync::Arc::get_mut(&mut effect.asset).unwrap().effect.remote_decal = "rock_body".into();
            let entity = world.spawn(effect).id();
            world.run_system(sys).unwrap();
            let decal = &world.get::<RemoteOn>(owner).unwrap().decal;
            let image = world.resource::<Assets<Image>>().get(decal).unwrap();
            assert_eq!(image.data.as_deref().unwrap(), &[gray, gray, gray, 255]);

            world.despawn(entity);
            world.run_system(sys).unwrap();
            crate::world::level::clear_install_caches(&mut world);
        }
    }

    /// RemoveVisualEffect (0x007A0150) chooses again (0x0079F7A0, at 0x007A0185) even where StopEffect destroys the
    /// picture at once: the lower crust's tint is laid again.
    #[test]
    fn removing_clipless_top_crust_restores_lower_tint() {
        use crate::scripting::install_data::test_table;
        use crate::world::level::Install;
        use paragon_core::game::effects::visuals::{Order, VisualOrder};
        use paragon_core::game::effects::{EffectData, Visual};
        use paragon_core::world::state::{effects_holder::Effects, object_table::ObjectId};
        use paragon_formats::gda::Cell::{Int, Text};
        let mut world = remote_world();
        let index = &world.resource::<Install>().0;
        index.add_virtual_file(
            "test",
            "m2da_base.gda",
            test_table(&["ID", "Worksheet"], &[&[Int(8), Text("vfx_base".into())]]),
        );
        index.add_virtual_file(
            "test",
            "vfx_base.gda",
            test_table(&["ID", "Priority"], &[&[Int(1), Int(10)], &[Int(2), Int(20)]]),
        );
        let candidate = |id| {
            let mut effect = EffectData {
                id,
                visual: Visual::Made,
                ..default()
            };
            effect.engine.set_ints(vec![0, 0, id]);
            effect
        };
        let holder = world
            .spawn((ObjectId(7), Effects(vec![candidate(1), candidate(2)].into())))
            .id();
        let owner = world.spawn(CharacterMesh::default()).id();
        let survivor = world.spawn(crust(owner, 1, 0.25)).id();
        let top = world.spawn(crust(owner, 2, 0.5)).id();
        let sys = world.register_system(remote_choices.pipe(remote_materials));
        world.run_system(sys).unwrap();
        assert_eq!(world.get::<RemoteOn>(owner).unwrap().effect, top);
        // The rules take the top effect off its holder and order its picture stopped; with no cessation clip the stop
        // destroys it.
        world.entity_mut(holder).insert(Effects(vec![candidate(1)].into()));
        world.write_message(VisualOrder::Visual(Order::Stop {
            holder: 7,
            id: 2,
            immediate: false,
        }));
        let remove = world.register_system(move |mut commands: Commands, mut effects: Query<&mut VisualEffect>| {
            let mut effect = effects.get_mut(top).unwrap();
            effect.removed = true;
            crate::render::vfx::playing::stop(&mut commands, top, &mut effect);
        });
        world.run_system(remove).unwrap();
        assert!(world.get::<VisualEffect>(top).is_none());
        world.run_system(sys).unwrap();
        let tint = world
            .get::<RemoteOn>(owner)
            .expect("lower crust still covers the figure");
        assert_eq!(tint.effect, survivor);
        assert_eq!(tint.params[1].x, 0.25);
    }

    #[test]
    fn equal_priority_attachments_use_effect_id_then_query_order_and_animate() {
        let mut world = remote_world();
        let owner = world.spawn(CharacterMesh::default()).id();
        world.spawn(crust(owner, 4, 0.25));
        let last_tie = world.spawn(crust(owner, 4, 0.5)).id();
        world.spawn(crust(owner, 2, 0.75));
        let sys = world.register_system(remote_choices.pipe(remote_materials));
        world.run_system(sys).unwrap();
        let applied = world.get::<RemoteOn>(owner).unwrap();
        assert_eq!(applied.effect, last_tie);
        assert_eq!(applied.params[1].x, 0.5);
        world
            .get_mut::<VisualEffect>(last_tie)
            .unwrap()
            .remote
            .as_mut()
            .unwrap()
            .alpha = 0.125;
        world.run_system(sys).unwrap();
        assert_eq!(world.get::<RemoteOn>(owner).unwrap().params[1].x, 0.125);

        // An attach that finds no character mesh leaves the active material in place.
        world.entity_mut(owner).remove::<CharacterMesh>();
        world.spawn(crust(owner, 5, 1.0));
        world.run_system(sys).unwrap();
        assert_eq!(world.get::<RemoteOn>(owner).unwrap().effect, last_tie);
        world.despawn(owner);
        let replacement = world.spawn(CharacterMesh::default()).id();
        world.run_system(sys).unwrap();
        assert!(world.get::<RemoteOn>(replacement).is_none());
    }

    #[test]
    fn same_frame_attachment_and_removal_restore_the_surviving_choice() {
        let mut world = remote_world();
        let owner = world.spawn(CharacterMesh::default()).id();
        let survivor = world.spawn(crust(owner, 1, 0.25)).id();
        let mut leaving = crust(owner, 2, 0.5);
        leaving.removed = true;
        let leaving = world.spawn(leaving).id();
        let sys = world.register_system(remote_materials);
        let updates = vec![
            RemoteUpdate {
                attached: Some(survivor),
                sort: (1, 0),
                chosen: None,
            },
            RemoteUpdate {
                attached: None,
                sort: (2, usize::MAX),
                chosen: Some((7, 1)),
            },
        ];
        world.run_system_with(sys, RemoteChoices { updates }).unwrap();
        assert_eq!(world.get::<RemoteOn>(owner).unwrap().effect, survivor);
        world.despawn(leaving);
        world.run_system_with(sys, RemoteChoices { updates: vec![] }).unwrap();
        assert_eq!(world.get::<RemoteOn>(owner).unwrap().effect, survivor);
        world.despawn(survivor);
        world.run_system_with(sys, RemoteChoices { updates: vec![] }).unwrap();
        assert!(world.get::<RemoteOn>(owner).is_none());
    }

    /// `ProvideRemoteMaterialParams` (0x004F8F50): a tinted crust effect (such as Threaten 90281, `fxa_glow_blue_c`
    /// with `Tint = 0xFFFF0000`) multiplies `asset.tint` into `mml_vRMPSettings[0]` and writes it to both the active
    /// private clone and the underlying original character handle when glow/fade overrides are active.
    #[test]
    fn tinted_crust_effect_applies_effect_tint_and_reaches_original_behind_glow() {
        use crate::render::glow::{PartTintUpdate, apply_part_tint};
        use crate::render::material::{
            character::{DaoCharacter, DaoCharacterParams},
            static_mesh::{DaoStatic, StaticInstances},
        };
        use crate::render::render_path::{PathMaterials, Vanilla};
        use crate::render::state::Draw;
        use bevy::ecs::system::RunSystemOnce;
        use std::sync::Arc;

        let mut world = remote_world();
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
                        attached: Some(effect_entity),
                        sort: (0, 0),
                        chosen: None,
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

    /// `Object::ApplyRemoteMaterial` (0x00546350): creature remote materials stop at `WeaponHolder` boundaries so
    /// held/sheathed weapon enchants are never overwritten or cleared, and `Cloth.mat` meshes (which omit
    /// `mml_tRMPDecal`) are skipped.
    #[test]
    fn creature_remote_material_excludes_weapon_holders_and_cloth() {
        use crate::creature::model_parts::WeaponHolder;
        use crate::render::material::character::{DaoCharacter, DaoCharacterParams};
        use crate::render::state::Draw;
        use std::sync::Arc;

        let make_char = |variant: f32| DaoCharacter {
            origin: None,
            params: DaoCharacterParams {
                variant: Vec4::new(variant, 0.0, 0.0, 0.0),
                ..DaoCharacterParams::default()
            },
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
        };

        let mut world = remote_world();
        let body_mat = world.resource_mut::<Assets<DaoCharacter>>().add(make_char(0.0));
        let cloth_mat = world.resource_mut::<Assets<DaoCharacter>>().add(make_char(f32::from(
            paragon_core::rendering::material_instance::CLOTH_VARIANT,
        )));
        let weapon_mat = world.resource_mut::<Assets<DaoCharacter>>().add(make_char(0.0));

        let creature = world.spawn_empty().id();
        world.spawn((ChildOf(creature), MeshMaterial3d(body_mat.clone())));
        world.spawn((ChildOf(creature), MeshMaterial3d(cloth_mat.clone())));
        let weapon_holder = world.spawn((ChildOf(creature), WeaponHolder)).id();
        world.spawn((ChildOf(weapon_holder), MeshMaterial3d(weapon_mat.clone())));

        let mut creature_fx = asset(true, None);
        creature_fx.effect.remote_material = Some(paragon_assets::RemoteMaterial {
            tint: [0.0, 1.0, 0.0, 1.0],
            falloff: 0.5,
            invert: false,
            alpha: 1.0,
        });
        let life = crate::render::vfx::playing::life_of(&creature_fx, false);
        let creature_effect = world
            .spawn(VisualEffect::new(Arc::new(creature_fx), life, creature, creature))
            .id();

        let mut weapon_fx = asset(true, Some(1));
        weapon_fx.effect.remote_material = Some(paragon_assets::RemoteMaterial {
            tint: [1.0, 0.0, 0.0, 1.0],
            falloff: 0.5,
            invert: false,
            alpha: 1.0,
        });
        let life = crate::render::vfx::playing::life_of(&weapon_fx, false);
        let weapon_effect = world
            .spawn(VisualEffect::new(
                Arc::new(weapon_fx),
                life,
                weapon_holder,
                weapon_holder,
            ))
            .id();

        let sys = world.register_system(remote_materials);
        world
            .run_system_with(
                sys,
                RemoteChoices {
                    updates: vec![
                        RemoteUpdate {
                            attached: Some(weapon_effect),
                            sort: (0, 0),
                            chosen: None,
                        },
                        RemoteUpdate {
                            attached: Some(creature_effect),
                            sort: (1, 1),
                            chosen: None,
                        },
                    ],
                },
            )
            .unwrap();

        let chars = world.resource::<Assets<DaoCharacter>>();
        assert_eq!(
            chars.get(&body_mat).unwrap().params.rmp[0],
            Vec4::new(0.0, 1.0, 0.0, 1.0)
        );
        assert_eq!(chars.get(&cloth_mat).unwrap().params.rmp[1].x, 0.0, "Cloth skipped");
        assert_eq!(
            chars.get(&weapon_mat).unwrap().params.rmp[0],
            Vec4::new(1.0, 0.0, 0.0, 1.0),
            "Weapon keeps its own enchant tint"
        );

        // Removing the creature effect clears the body without wiping the weapon enchant.
        world.despawn(creature_effect);
        world
            .run_system_with(sys, RemoteChoices { updates: Vec::new() })
            .unwrap();
        let chars = world.resource::<Assets<DaoCharacter>>();
        assert_eq!(chars.get(&body_mat).unwrap().params.rmp[1].x, 0.0);
        assert_eq!(
            chars.get(&weapon_mat).unwrap().params.rmp[0],
            Vec4::new(1.0, 0.0, 0.0, 1.0),
            "Weapon enchant survives creature remote removal"
        );
    }
}
