//! Corpse opacity and per-part material state.

use crate::render::material_fade::{CameraFaded, ENDED_MULTIPLIER, FadeAssets, FadeMode, sanitize_override};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::scripting::{Draws, scene_model::SceneFaded};
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use std::collections::VecDeque;
use std::sync::Arc;

/// A figure's mesh while its corpse fades (`fade_corpses`): its material made its own, and the pass's own state and
/// draw-group order, which the fade's end gives back (`MaterialStateOverride::End` 0x004F3200).
#[derive(Component, Clone, Copy)]
#[component(storage = "SparseSet")]
pub(crate) struct Fading(crate::render::state::Draw, f32, crate::render::state::GroupOrders);

/// Decay owns this drawing until the rules clear its fade, even at zero opacity in the pool.
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(in crate::scripting) struct CorpseFadeActive;

type CorpseFades = Arc<Vec<(Entity, Option<f32>)>>;

/// Deliver the end once, including when a pooled drawing is shown again without an intervening fade to 1.
pub(in crate::scripting) fn corpse_fades(
    mut commands: Commands,
    creatures: Query<(Entity, &Draws, Has<CorpseFadeActive>)>,
    objects: Query<(&CreatureData, &ModelState), With<Object>>,
    mut fades: Local<CorpseFades>,
) -> CorpseFades {
    // The pipe consumes its share before the next run, so the collection keeps its capacity.
    let buffer = Arc::make_mut(&mut fades);
    buffer.clear();
    for (entity, draws, active) in &creatures {
        let Ok((creature, model)) = objects.get(draws.0) else {
            continue;
        };
        let alpha = creature.decay.fade.map(|alpha| alpha * model.fade_scale);
        match (active, alpha) {
            (false, None) => continue,
            // The scene's cached alpha no longer describes the meshes. Invalidate it before the
            // scene can release an out-of-scene fade or skip an unchanged alpha on revival.
            (false, Some(_)) => {
                commands.entity(entity).insert(CorpseFadeActive).remove::<SceneFaded>();
            }
            (true, None) => {
                commands.entity(entity).remove::<CorpseFadeActive>();
            }
            (true, Some(_)) => {}
        }
        buffer.push((entity, alpha));
    }
    Arc::clone(&fades)
}

/// Decay visits the whole drawing, including hidden LOD variants. Only parts that acquired a
/// private material during decay need an end write when the drawing returns to the scene.
pub(in crate::scripting) fn fade_corpses(
    In(fades): In<CorpseFades>,
    mut commands: Commands,
    // A landed arrow can hang from a creature hook. Its own fade owns that subtree.
    children: Query<&Children, Without<crate::render::vfx::Landed>>,
    mut meshes: Query<(&mut PathMaterials, Option<&Fading>, Has<CameraFaded>)>,
    mut assets: FadeAssets,
    mut pending: Local<VecDeque<Entity>>,
) {
    for &(entity, alpha) in fades.iter() {
        if let Ok(parts) = children.get(entity) {
            pending.extend(parts.iter());
        }
        while let Some(part) = pending.pop_front() {
            if let Ok(parts) = children.get(part) {
                pending.extend(parts.iter());
            }
            let Ok((mut materials, fading, camera)) = meshes.get_mut(part) else {
                continue;
            };
            let saved;
            let fading = if let Some(fading) = fading {
                fading
            } else {
                if alpha.is_none() {
                    continue;
                }
                let Vanilla::Character(handle) = &materials.vanilla else {
                    if camera {
                        assets.set(&mut commands, part, &mut materials, ENDED_MULTIPLIER, FadeMode::Model);
                    }
                    continue;
                };
                let original = materials.original_character().unwrap_or(handle);
                let Some(m) = assets.characters.get(original) else {
                    continue;
                };
                saved = Fading(m.state, m.order, m.orders);
                sanitize_override(&mut materials);
                assets.begin_fade(&mut materials, FadeMode::Model);
                commands.entity(part).insert(saved).remove::<CameraFaded>();
                &saved
            };
            fade_part(
                &mut commands,
                part,
                entity,
                &mut materials,
                Some(fading),
                alpha.unwrap_or(ENDED_MULTIPLIER),
                &mut assets.characters,
            );
            if alpha.is_none() {
                commands.entity(part).remove::<Fading>();
                if let Some(ov) = materials.override_state.as_deref_mut() {
                    ov.fade = None;
                    if ov.tint.is_none() {
                        materials.override_state = None;
                    } else {
                        ov.keep_own = true;
                    }
                }
            }
        }
    }
}

/// One mesh given the model's opacity `alpha` (`AnimBase::ApplyModelOpacity` 0x00A61280,
/// `render::material_fade::apply_model_opacity`): below 1 mml_fOpacityMultiplier on its character material is `alpha`,
/// blended; at 1 it is 1, under the pass's own state. The first fade makes the material its own (`Fading`), as a model
/// drawn at run time (an arrow, arrows.rs) shares its materials with those drawn with it.
pub(crate) fn fade_part(
    commands: &mut Commands,
    part: Entity,
    group: Entity,
    materials: &mut crate::render::render_path::PathMaterials,
    fading: Option<&Fading>,
    alpha: f32,
    characters: &mut Assets<crate::render::material::DaoCharacter>,
) {
    use crate::render::material_fade::{ENDED_MULTIPLIER, faded_state};
    use crate::render::render_path::Vanilla;
    use paragon_core::rendering::material_instance::{ModelOpacity, apply_model_opacity};
    let (own_state, own_order, own_orders) = if let Some(fading) = fading {
        (fading.0, fading.1, fading.2)
    } else {
        let Vanilla::Character(handle) = &materials.vanilla else {
            return;
        };
        let original = materials.original_character().unwrap_or(handle);
        let Some((state, order, orders)) = characters.get(original).map(|m| (m.state, m.order, m.orders)) else {
            return;
        };
        let Some(own) = characters.get(handle).cloned() else {
            return;
        };
        materials.vanilla = Vanilla::Character(characters.add(own));
        materials.override_state = None;
        commands.entity(part).insert(Fading(state, order, orders));
        (state, order, orders)
    };
    if let Vanilla::Character(handle) = &materials.vanilla
        && let Some(mut m) = characters.get_mut(handle)
    {
        match apply_model_opacity(alpha) {
            // At exactly 0 (the fade's end) the passes are not drawn (`MaterialObjectInstance::Render` 0x004F5840).
            // Corpse decay passes `flag = true` to `AnimBase::ApplyModelOpacity` (0x00A61280), setting
            // `FADEOUT_OBJECT | FADEOUT_PRE_EMITTER` (0x80010 -> `PreEmitterFadeoutGeometry`, excluded from shadow maps).
            ModelOpacity::Faded(alpha) => {
                m.params.misc.x = alpha;
                m.state = faded_state(own_state, Some(alpha), crate::render::state::FadeMode::Model);
                m.order = own_orders.faded_order(own_order, crate::render::state::FadeMode::Model, true);
                commands.entity(part).try_insert((
                    crate::render::shadow::FadeoutObject,
                    crate::render::draw_order::FadeGroup(group),
                ));
            }
            ModelOpacity::Ended => {
                m.params.misc.x = ENDED_MULTIPLIER;
                m.state = own_state;
                m.order = own_order;
                commands.entity(part).try_remove::<(
                    crate::render::shadow::FadeoutObject,
                    crate::render::draw_order::FadeGroup,
                )>();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::glow::PartTintUpdate;
    use crate::render::material::{
        DaoCharacter,
        static_mesh::{DaoStatic, StaticInstances},
    };
    use crate::render::material_fade::tests::{character_material, tint_part};
    use crate::render::shadow::FadeoutObject;
    use crate::render::state::Draw;
    use crate::scripting::{objects::spawn_drawing, plugin::model_fades, rules::rules_mut};
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::rendering::material_instance::MODEL_OPACITY_FLOOR;
    use paragon_core::world::{objects::scene, state::object::ObjectType};

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Assets<DaoCharacter>>();
        world
    }

    /// A character material whose own mml_fOpacityMultiplier is `opacity`.
    fn material(world: &mut World, opacity: f32) -> Handle<DaoCharacter> {
        character_material(world, opacity, Vec4::ZERO)
    }

    fn part(world: &mut World, vanilla: Vanilla) -> Entity {
        world.spawn(PathMaterials::new(vanilla, None)).id()
    }

    fn fade(world: &mut World, part: Entity, alpha: f32) {
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: Query<(&mut PathMaterials, Option<&Fading>)>,
                      mut characters: ResMut<Assets<DaoCharacter>>| {
                    let (mut materials, fading) = meshes.get_mut(part).unwrap();
                    fade_part(
                        &mut commands,
                        part,
                        part,
                        &mut materials,
                        fading,
                        alpha,
                        &mut characters,
                    );
                },
            )
            .unwrap();
    }

    fn handle(world: &World, part: Entity) -> Handle<DaoCharacter> {
        match &world.get::<PathMaterials>(part).unwrap().vanilla {
            Vanilla::Character(h) => h.clone(),
            _ => panic!("a character mesh"),
        }
    }

    fn character(world: &World, part: Entity) -> &DaoCharacter {
        world
            .resource::<Assets<DaoCharacter>>()
            .get(&handle(world, part))
            .unwrap()
    }

    fn drawn(world: &World, part: Entity) -> (f32, Draw) {
        let m = character(world, part);
        (m.params.misc.x, m.state)
    }

    fn creature() -> (App, u32, Entity, Entity) {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<Assets<DaoCharacter>>()
            .init_resource::<Assets<DaoStatic>>()
            .init_resource::<StaticInstances>()
            .add_systems(Update, model_fades());
        let world = app.world_mut();
        let rules = rules_mut(world);
        let origin = paragon_core::math::Vec3::ZERO;
        let area = rules.add(ObjectType::Area, "area", "area", rules.module(), origin);
        let id = rules.add(ObjectType::Creature, "ogre", "ogre", area, origin);
        let drawing = spawn_drawing(world, id, ());
        let original = material(world, 1.0);
        let mesh = part(world, Vanilla::Character(original));
        world.entity_mut(drawing).add_child(mesh);
        (app, id, drawing, mesh)
    }

    #[test]
    fn out_of_scene_creatures_do_not_clone_materials_and_release_fade_overrides() {
        let (mut app, id, drawing, mesh) = creature();
        let original = handle(app.world(), mesh);
        rules_mut(app.world_mut()).model_state_mut(id).unwrap().scene = scene::Scene::gone();
        let check = |app: &App, faded| {
            let world = app.world();
            assert_eq!(world.get::<SceneFaded>(drawing).is_some(), faded);
            assert_eq!(world.get::<CameraFaded>(mesh).is_some(), faded);
            assert_eq!(world.get::<FadeoutObject>(mesh).is_some(), faded);
        };
        app.update();
        check(&app, false);
        assert_eq!(app.world().resource::<Assets<DaoCharacter>>().len(), 1);

        rules_mut(app.world_mut()).model_state_mut(id).unwrap().scene = scene::Scene::default();
        scene::set_fade(rules_mut(app.world_mut()), id, 0.5);
        app.update();
        check(&app, true);
        assert_eq!(app.world().resource::<Assets<DaoCharacter>>().len(), 2);

        rules_mut(app.world_mut()).model_state_mut(id).unwrap().scene = scene::Scene::gone();
        app.update();
        check(&app, false);
        assert_eq!(handle(app.world(), mesh), original);
    }

    /// Binding a hidden actor lets the cutscene drive its clips until it unbinds,
    /// including after subsequent model-fade passes.
    #[test]
    fn scene_fades_leave_hidden_cutscene_actors_awake_until_release() {
        use crate::conversation::cutscene::Acting;
        use crate::creature::{clipset::ClipSet, pose_gate};
        use bevy::animation::{AnimationPlayer, graph::AnimationNodeIndex};

        let (mut app, id, drawing, _) = creature();
        pose_gate::register(&mut app);
        rules_mut(app.world_mut()).model_state_mut(id).unwrap().scene = scene::Scene::gone();
        let mut player = AnimationPlayer::default();
        let node = AnimationNodeIndex::new(1);
        player.play(node).seek_to(0.5);
        app.world_mut().entity_mut(drawing).insert((player, ClipSet::new()));
        let paused = |app: &App| {
            app.world()
                .get::<AnimationPlayer>(drawing)
                .unwrap()
                .animation(node)
                .unwrap()
                .is_paused()
        };
        app.update();
        assert!(paused(&app));
        // Clips started while hidden must also wait for the scene or cutscene.
        let other = AnimationNodeIndex::new(2);
        app.world_mut().get_mut::<AnimationPlayer>(drawing).unwrap().play(other);
        app.update();
        assert!(
            app.world()
                .get::<AnimationPlayer>(drawing)
                .unwrap()
                .animation(other)
                .unwrap()
                .is_paused()
        );
        app.world_mut().entity_mut(drawing).insert(Acting);
        app.update();
        let player = app.world().get::<AnimationPlayer>(drawing).unwrap();
        assert_eq!(player.animation(node).unwrap().seek_time(), 0.5);
        assert!(!player.animation(other).unwrap().is_paused());
        assert!(!paused(&app));
        app.update();
        assert!(
            !paused(&app),
            "the next fade pass paused an actor still bound to a cutscene"
        );
        app.world_mut().entity_mut(drawing).remove::<Acting>();
        app.update();
        assert!(paused(&app));
    }

    fn decay(app: &mut App, id: u32, alpha: f32) {
        rules_mut(app.world_mut()).creature_mut(id).unwrap().decay.fade = Some(alpha);
        app.update();
    }

    fn assert_restored(world: &World, mesh: Entity, state: Draw, order: f32) {
        let m = character(world, mesh);
        assert_eq!(m.params.misc.x, ENDED_MULTIPLIER);
        assert_eq!(m.state, state);
        assert_eq!(m.order, order);
        assert!(world.get::<Fading>(mesh).is_none());
        assert!(world.get::<FadeoutObject>(mesh).is_none());
        assert!(world.get::<CameraFaded>(mesh).is_none());
    }

    #[test]
    fn showing_a_pooled_corpse_restores_the_exact_pass_in_one_frame() {
        let (mut app, id, drawing, mesh) = creature();
        let original = handle(app.world(), mesh);
        let state = Draw {
            color_write_mask: 0b0111,
            cull: None,
            ..Draw::opaque()
        };
        {
            let mut assets = app.world_mut().resource_mut::<Assets<DaoCharacter>>();
            let mut m = assets.get_mut(&original).unwrap();
            m.state = state;
            m.order = -17_998.0;
            m.params.misc.x = 0.6;
        }

        decay(&mut app, id, 1.0);
        assert_eq!(drawn(app.world(), mesh), (1.0, state));
        decay(&mut app, id, 0.25);
        assert_eq!(drawn(app.world(), mesh), (0.25, state.faded(FadeMode::Model)));
        assert_eq!(character(app.world(), mesh).order, -12_998.0);
        decay(&mut app, id, 0.0);
        let (alpha, skipped) = drawn(app.world(), mesh);
        assert_eq!(alpha, 0.0);
        assert_eq!(skipped, state.faded(FadeMode::Model).skipped());
        assert!(!skipped.depth_write && skipped.color_write_mask == 0);
        assert!(app.world().get::<Fading>(mesh).is_some());
        assert!(app.world().get::<FadeoutObject>(mesh).is_some());

        scene::set_visibility_immediate(rules_mut(app.world_mut()), id, true);
        app.update();
        assert_restored(app.world(), mesh, state, -17_998.0);
        assert!(app.world().get::<CorpseFadeActive>(drawing).is_none());
        assert_eq!(
            app.world()
                .resource::<Assets<DaoCharacter>>()
                .get(&original)
                .unwrap()
                .params
                .misc
                .x,
            0.6
        );
    }

    #[test]
    fn repeated_reuse_restores_hidden_lods_and_leaves_arrow_fades_alone() {
        let (mut app, id, drawing, body) = creature();
        let shared = handle(app.world(), body);
        let lod = part(app.world_mut(), Vanilla::Character(shared.clone()));
        let variant = app
            .world_mut()
            .spawn((ChildOf(drawing), Visibility::Hidden))
            .add_child(lod)
            .id();
        let arrow = part(app.world_mut(), Vanilla::Character(shared));
        let landed = crate::render::vfx::Landed {
            timeout: 0.0,
            alpha_fade: true,
            t: 0.5,
            ceasing: Some(1.0),
        };
        fade(app.world_mut(), arrow, landed.alpha().unwrap());
        app.world_mut().spawn((ChildOf(drawing), landed)).add_child(arrow);
        let arrow_material = handle(app.world(), arrow);

        for _ in 0..2 {
            decay(&mut app, id, 0.0);
            for mesh in [body, lod] {
                assert_eq!(drawn(app.world(), mesh).1.color_write_mask, 0);
            }
            scene::set_visibility_immediate(rules_mut(app.world_mut()), id, true);
            app.update();
            for mesh in [body, lod] {
                assert_restored(app.world(), mesh, Draw::opaque(), -18_000.0);
            }
            assert!(app.world().get::<CorpseFadeActive>(drawing).is_none());
            assert_eq!(drawn(app.world(), arrow), (0.5, Draw::opaque().faded(FadeMode::Model)));
            assert!(app.world().get::<Fading>(arrow).is_some());
            assert!(app.world().get::<FadeoutObject>(arrow).is_some());
        }
        app.world_mut().entity_mut(variant).insert(Visibility::Inherited);
        app.update();
        assert_restored(app.world(), lod, Draw::opaque(), -18_000.0);
        fade(app.world_mut(), arrow, 1.0);
        assert_eq!(handle(app.world(), arrow), arrow_material);
        assert_eq!(drawn(app.world(), arrow), (1.0, Draw::opaque()));
        assert!(app.world().get::<FadeoutObject>(arrow).is_none());
    }

    #[test]
    fn revival_reapplies_unchanged_camera_alpha_and_preserves_glow_and_frost() {
        for glow_before_decay in [true, false] {
            let (mut app, id, drawing, mesh) = creature();
            let glow = PartTintUpdate::Glow(Vec3::new(0.25, 0.5, 0.75));
            if glow_before_decay {
                tint_part(app.world_mut(), mesh, glow);
            }
            scene::set_fade(rules_mut(app.world_mut()), id, 0.35);
            app.update();
            assert!(app.world().get::<SceneFaded>(drawing).is_some());
            decay(&mut app, id, 0.0);
            if !glow_before_decay {
                tint_part(app.world_mut(), mesh, glow);
            }
            let tint = character(app.world(), mesh).params.tint;
            assert_ne!(tint, Vec4::ZERO);
            let frost = [Vec4::new(0.3, 0.7, 1.0, 1.0), Vec4::new(0.8, 0.6, 0.0, 1.0)];
            let decal = app
                .world_mut()
                .get_resource_or_init::<Assets<Image>>()
                .add(Image::default());
            let active = handle(app.world(), mesh);
            {
                let mut assets = app.world_mut().resource_mut::<Assets<DaoCharacter>>();
                let mut m = assets.get_mut(&active).unwrap();
                m.params.rmp = frost;
                m.remote_decal = decal.clone();
            }

            let rules = rules_mut(app.world_mut());
            scene::set_visibility_target(rules, id, false);
            scene::set_visibility_target(rules, id, true);
            app.update();
            assert_eq!(drawn(app.world(), mesh), (0.35, Draw::opaque().faded(FadeMode::Model)));
            assert_eq!(character(app.world(), mesh).order, -12_000.0);
            assert!(app.world().get::<Fading>(mesh).is_none());
            assert!(app.world().get::<SceneFaded>(drawing).is_some());
            assert!(app.world().get::<CameraFaded>(mesh).is_some());
            assert!(app.world().get::<FadeoutObject>(mesh).is_some());
            let m = character(app.world(), mesh);
            assert_eq!(m.params.tint, tint);
            assert_eq!(m.params.rmp, frost);
            assert_eq!(m.remote_decal, decal);

            scene::set_fade(rules_mut(app.world_mut()), id, 1.0);
            app.update();
            assert_restored(app.world(), mesh, Draw::opaque(), -18_000.0);
            assert!(app.world().get::<SceneFaded>(drawing).is_none());
            tint_part(app.world_mut(), mesh, PartTintUpdate::Glow(Vec3::ZERO));
            assert_restored(app.world(), mesh, Draw::opaque(), -18_000.0);
            let m = character(app.world(), mesh);
            assert_eq!(m.params.tint, Vec4::ZERO);
            assert_eq!(m.params.rmp, frost);
            assert_eq!(m.remote_decal, decal);
        }
    }

    /// `ApplyModelOpacity` 0x00A61280 below 1: the multiplier is the opacity itself (0x004F43C0), not times the
    /// material's own, blended under mode 4; the material shared with others is untouched.
    #[test]
    fn a_corpse_part_below_one_is_drawn_at_the_opacity_blended() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let part = part(&mut world, Vanilla::Character(material.clone()));
        fade(&mut world, part, 0.25);
        assert_eq!(drawn(&world, part), (0.25, Draw::opaque().faded(FadeMode::Model)));
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&material)
                .unwrap()
                .params
                .misc
                .x,
            0.5
        );
    }

    /// Below 0 is 0 (0x00A612D3-0x00A612E0), and a faded instance at exactly 0 draws none of its passes
    /// (`MaterialObjectInstance::Render` 0x004F5840, 0x004F58DD to 0x004F58EA): neither colour nor depth is written, at
    /// the fade's own 0 as well. Just above 0 the part is drawn, blended under mode 4.
    #[test]
    fn a_corpse_part_at_zero_or_below_draws_nothing() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = part(&mut world, Vanilla::Character(material));
        for alpha in [-1.0, 0.0] {
            fade(&mut world, part, alpha);
            let (opacity, state) = drawn(&world, part);
            assert_eq!(opacity, MODEL_OPACITY_FLOOR);
            assert_eq!(state, Draw::opaque().faded(FadeMode::Model).skipped());
            assert!(!state.depth_write && state.color_write_mask == 0);
        }
        fade(&mut world, part, 0.01);
        assert_eq!(drawn(&world, part), (0.01, Draw::opaque().faded(FadeMode::Model)));
    }

    /// 1 or more ends it (End 0x004F3200): multiplier 1 and the pass's own state, unblended, whether faded before or
    /// not.
    #[test]
    fn a_corpse_part_at_one_is_drawn_unblended_at_one() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let at_once = part(&mut world, Vanilla::Character(material.clone()));
        fade(&mut world, at_once, 1.0);
        assert_eq!(drawn(&world, at_once), (ENDED_MULTIPLIER, Draw::opaque()));
        let after = part(&mut world, Vanilla::Character(material));
        fade(&mut world, after, 0.5);
        fade(&mut world, after, 1.0);
        assert_eq!(drawn(&world, after), (ENDED_MULTIPLIER, Draw::opaque()));
        fade(&mut world, after, 0.25);
        assert_eq!(drawn(&world, after), (0.25, Draw::opaque().faded(FadeMode::Model)));
    }

    /// A NaN ends the fade (the unordered FCOMP at 0x00A61346).
    #[test]
    fn a_corpse_part_given_nan_is_drawn_unblended_at_one() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = part(&mut world, Vanilla::Character(material));
        fade(&mut world, part, 0.5);
        fade(&mut world, part, f32::NAN);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
    }

    /// Every part of the model at the same opacity (0x00A61371-0x00A6143A), each on its own copy of a shared material.
    #[test]
    fn every_part_of_a_corpse_is_given_the_same_opacity_on_its_own_material() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let parts = [
            part(&mut world, Vanilla::Character(material.clone())),
            part(&mut world, Vanilla::Character(material.clone())),
        ];
        for p in parts {
            fade(&mut world, p, 0.25);
        }
        for p in parts {
            assert_eq!(drawn(&world, p).0, 0.25);
            assert_ne!(handle(&world, p), material);
        }
        assert_ne!(handle(&world, parts[0]), handle(&world, parts[1]));
    }

    /// No model, nothing done (0x00A612C1): a part with no character material is left as it is.
    #[test]
    fn a_part_with_no_model_material_is_left_alone() {
        let mut world = world();
        let part = part(&mut world, Vanilla::Character(Handle::default()));
        fade(&mut world, part, 0.25);
        assert_eq!(handle(&world, part), Handle::default());
        assert!(world.get::<Fading>(part).is_none());
    }

    #[test]
    fn corpse_fade_routes_to_pre_emitter_fadeout_order_and_excludes_from_shadows() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = part(&mut world, Vanilla::Character(material));
        fade(&mut world, part, 0.4);
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&handle(&world, part))
                .unwrap()
                .order,
            -13_000.0
        );
        assert!(world.get::<crate::render::shadow::FadeoutObject>(part).is_some());

        fade(&mut world, part, 1.0);
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&handle(&world, part))
                .unwrap()
                .order,
            -18_000.0
        );
        assert!(world.get::<crate::render::shadow::FadeoutObject>(part).is_none());
    }
}
