//! The effects' lights in the scene: each running effect's point lights ("nplt") join the scene's light manager as the
//! effect starts, are given the values the effect's clips and a cutscene write each frame, and leave as it ends. Which
//! drawn thing holds which of them is the manager's choice (render/lights.rs).

use crate::render::vfx::playing::{VisualEffect, node_of};
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use crate::world::level::lights::{LevelLights, LightSceneId};
use bevy::ecs::{entity_disabling::Disabled, lifecycle::HookContext, world::DeferredWorld};
use bevy::prelude::*;
use paragon_core::rendering::lights::LightId;

/// What a cutscene's light actions (33 radius, 34 intensity, 35 colour: `EC::Cutscene::Actor::SetLightRadius`
/// 0x007D0B80, `SetLightIntensity` 0x007D0C80, `SetLightColor` 0x007D0C00) last wrote to the lights of an actor's
/// model, on the actor's entity; nothing restores them (the reading of the cut's destructors). Its presence is also the
/// priority mark: `Actor::SetModel` (call 0x007DEAA4) marks every light of the model (`MarkPriority`, 0x0053CC30, node
/// +0x194), and nothing clears the mark.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CutLight(pub(crate) paragon_core::conversation::cutscene::step::Light);

/// Each running effect's lights in the scene, in the order of its `lights`.
#[derive(Component, Default)]
#[component(on_discard = discard)]
pub(crate) struct EffectLightHandles {
    scene: Option<LightSceneId>,
    ids: Vec<LightId>,
}

impl EffectLightHandles {
    fn clear(&mut self, lights: &mut LevelLights) {
        if self.scene.take() == Some(lights.id) {
            lights.scene.manager.remove_model(&self.ids);
        }
        self.ids.clear();
    }
}

fn discard(mut world: DeferredWorld, context: HookContext) {
    release(&mut world, context.entity);
}

pub(super) fn release(world: &mut DeferredWorld, entity: Entity) {
    if let Some(mut handles) = world.get_mut::<EffectLightHandles>(entity)
        && handles.scene.is_some()
    {
        let mut old = std::mem::take(&mut *handles);
        if let Some(mut lights) = world.get_resource_mut::<LevelLights>() {
            old.clear(&mut lights);
        }
    }
}

/// The effects' lights as the scene has them this frame: an effect's lights join as it is first seen (`AddLights`
/// 0x00464E30; their waves are made then, as `Instantiate` 0x0055FAC0 makes them with the node) and leave when it is
/// gone (`RemoveLights` 0x00465190); in between each takes its node's place, its live colour, radius and intensity, its
/// owner's visibility (`CRoom::Show` 0x005D2360 / `CCObject::ApplyShownInRoomFlag` 0x0069A7A0 via `InheritedVisibility`
/// on `effect.root`), and the priority mark once its owner is a cutscene's actor.
pub(crate) fn light_effects(
    lights: Option<ResMut<LevelLights>>,
    mut effects: Query<(&mut VisualEffect, &mut EffectLightHandles), Without<Disabled>>,
    cut: Query<&CutLight>,
    globals: Query<&GlobalTransform>,
    visibility: Query<&InheritedVisibility>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut disabled: Query<&mut EffectLightHandles, With<Disabled>>,
) {
    let Some(mut lights) = lights else { return };
    let lights = &mut *lights;
    for mut handles in &mut disabled {
        handles.clear(lights);
    }
    let to_level = roots.single().ok().map(|root| root.affine().inverse());
    // Traverse the effect query itself, in its original order. Each add_model consumes wave RNG.
    for (mut effect, mut joined) in &mut effects {
        let Some(to_level) = to_level.filter(|_| !effect.lights.is_empty()) else {
            if joined.scene.is_some() {
                joined.clear(lights);
            }
            continue;
        };
        let effect = &mut *effect;
        let manager = &mut lights.scene.manager;
        let (nodes, extra) = (&effect.nodes, &effect.extra_nodes);
        let place_of = |item, copy| {
            node_of(nodes, extra, item, copy)
                .and_then(|n| globals.get(n).ok())
                .map_or(Vec3::ZERO, |g| to_level.transform_point3(g.translation()))
                .core()
        };
        if joined.scene != Some(lights.id) {
            joined.ids = manager.add_model(effect.lights.iter().map(|l| l.node(place_of(l.item, l.copy))));
            joined.scene = Some(lights.id);
        }
        let cut = cut.get(effect.cutscene_actor.unwrap_or(effect.owner)).ok();
        let shown = visibility.get(effect.root).map_or(true, |v| v.get())
            && effect
                .cutscene_actor
                .is_none_or(|actor| visibility.get(actor).map_or(true, |v| v.get()));
        for (light, &id) in effect.lights.iter_mut().zip(&joined.ids) {
            if let Some(cut) = cut {
                light.apply_cut(&cut.0, &effect.bound);
            }
            let Some(node) = manager.light_mut(id) else { continue };
            light.write_into(node, place_of(light.item, light.copy));
            node.shown = shown;
            node.priority |= cut.is_some();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::lights::light_level_meshes;
    use crate::render::material::static_mesh::DynamicLights;
    use crate::render::vfx::asset::EffectAsset;
    use crate::render::vfx::playing::spawn_visual;
    use crate::render::vfx::start::spawn_effect;
    use paragon_core::rendering::lights::effect::LightSim;
    use paragon_core::rendering::lights::manager::ListKind;
    use std::sync::Arc;

    #[test]
    fn effect_lights_follow_owner_visibility() {
        let mut app = App::new();
        app.insert_resource(LevelLights::of_lamps(Vec::new(), Vec::new(), 3))
            .init_resource::<DynamicLights>()
            .add_systems(
                Update,
                (light_effects, (|| Vec::new()).pipe(light_level_meshes)).chain(),
            );

        let level_root = app.world_mut().spawn((LevelRoot, GlobalTransform::default())).id();
        let owner = app
            .world_mut()
            .spawn((Transform::IDENTITY, GlobalTransform::default()))
            .id();
        let mut meshes = Assets::<Mesh>::default();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let root_entity = {
            let mut commands = Commands::new(&mut queue, app.world());
            let mut effect = spawn_effect(
                &mut commands,
                crate::render::vfx::materials::SpawnResources::meshes_only(&mut meshes),
                Arc::new(EffectAsset::default()),
                owner,
                &[],
                level_root,
                None,
                1.0,
            );
            let root = effect.root;
            effect.lights.push(LightSim {
                item: 0,
                copy: 0,
                colour: [1.0, 0.5, 0.25, 1.0],
                radius: 8.0,
                domain: 2,
                tint: [1.0; 4],
                wave: (0.0, 0.0, 0.0),
                intensity: 1.0,
            });
            spawn_visual(&mut commands, Name::new("test vfx light"), effect);
            root
        };
        queue.apply(app.world_mut());

        // Hidden owner hierarchy (e.g. RoomEffect under a hidden RoomNode, or hidden creature/placeable).
        app.world_mut()
            .entity_mut(root_entity)
            .insert(InheritedVisibility::HIDDEN);
        app.update();
        {
            let lights = app.world().resource::<LevelLights>();
            let id = lights.scene.manager.list(ListKind::LevelDynamic)[0];
            assert!(!lights.scene.manager.light(id).unwrap().shown);
            assert!(app.world().resource::<DynamicLights>().lights().is_empty());
        }

        // Becoming visible turns the dynamic light back on and collects it for level shaders.
        app.world_mut()
            .entity_mut(root_entity)
            .insert(InheritedVisibility::VISIBLE);
        app.update();
        {
            let lights = app.world().resource::<LevelLights>();
            let id = lights.scene.manager.list(ListKind::LevelDynamic)[0];
            assert!(lights.scene.manager.light(id).unwrap().shown);
            assert_eq!(app.world().resource::<DynamicLights>().lights().len(), 1);
        }
    }

    #[test]
    fn crust_cutscene_light_reads_cut_light_and_visibility_from_cutscene_actor() {
        let mut app = App::new();
        app.insert_resource(LevelLights::of_lamps(Vec::new(), Vec::new(), 3))
            .init_resource::<DynamicLights>()
            .add_systems(
                Update,
                (light_effects, (|| Vec::new()).pipe(light_level_meshes)).chain(),
            );

        let level_root = app.world_mut().spawn((LevelRoot, GlobalTransform::default())).id();
        let target = app
            .world_mut()
            .spawn((Transform::IDENTITY, GlobalTransform::default()))
            .id();
        let actor = app
            .world_mut()
            .spawn((
                Transform::IDENTITY,
                InheritedVisibility::VISIBLE,
                CutLight(paragon_core::conversation::cutscene::step::Light {
                    radius: Some(15.0),
                    intensity: Some(2.0),
                    colour: Some([0.2, 0.4, 0.8]),
                }),
            ))
            .id();
        let mut meshes = Assets::<Mesh>::default();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let root_entity = {
            let mut commands = Commands::new(&mut queue, app.world());
            let mut effect = spawn_effect(
                &mut commands,
                crate::render::vfx::materials::SpawnResources::meshes_only(&mut meshes),
                Arc::new(EffectAsset::default()),
                target,
                &[],
                level_root,
                None,
                1.0,
            );
            let root = effect.root;
            effect.cutscene_actor = Some(actor);
            effect.lights.push(LightSim {
                item: 0,
                copy: 0,
                colour: [1.0, 1.0, 1.0, 1.0],
                radius: 5.0,
                domain: 2,
                tint: [1.0; 4],
                wave: (0.0, 0.0, 0.0),
                intensity: 1.0,
            });
            spawn_visual(&mut commands, Name::new("cutscene crust light"), effect);
            root
        };
        queue.apply(app.world_mut());
        app.world_mut()
            .entity_mut(root_entity)
            .insert(InheritedVisibility::VISIBLE);

        app.update();
        {
            let lights = app.world().resource::<LevelLights>();
            let id = lights.scene.manager.list(ListKind::LevelDynamic)[0];
            let node = lights.scene.manager.light(id).unwrap();
            assert!(node.shown);
            assert!(node.priority, "cutscene actor light is marked priority");
            let paragon_core::rendering::lights::node::LightKind::Point(point) = node.kind else {
                panic!("expected point light");
            };
            assert_eq!(point.radius, 15.0);
        }

        // Hiding the crust actor turns its light off even while the target creature stays visible.
        app.world_mut().entity_mut(actor).insert(InheritedVisibility::HIDDEN);
        app.update();
        {
            let lights = app.world().resource::<LevelLights>();
            let id = lights.scene.manager.list(ListKind::LevelDynamic)[0];
            assert!(!lights.scene.manager.light(id).unwrap().shown);
        }
    }

    fn lamp(radius: f32) -> LightSim {
        LightSim {
            item: 0,
            copy: 0,
            colour: [1.0; 4],
            radius,
            domain: 2,
            tint: [1.0; 4],
            wave: (0.5, 0.1, 0.03),
            intensity: 1.0,
        }
    }

    fn scene() -> (App, Entity, [Entity; 2]) {
        let mut app = App::new();
        app.insert_resource(LevelLights::of_lamps(vec![], vec![], 3))
            .add_systems(PostUpdate, light_effects);
        let root = app.world_mut().spawn((LevelRoot, GlobalTransform::default())).id();
        let effects = [1.0, 3.0].map(|radius| {
            let mut effect = VisualEffect::bare(default(), root);
            effect.lights = vec![lamp(radius), lamp(radius + 1.0)];
            app.world_mut().spawn(effect).id()
        });
        app.update();
        (app, root, effects)
    }

    fn registered(app: &App) -> &[LightId] {
        app.world()
            .resource::<LevelLights>()
            .scene
            .manager
            .list(ListKind::LevelDynamic)
    }

    #[test]
    fn registrations_consume_waves_in_effect_then_node_order_and_survive_steady_frames() {
        use paragon_core::rendering::lights::manager::LightManager;
        let (mut app, _, [a, b]) = scene();
        let mut expected = LightManager::new(3);
        let ids = expected.add_model((1..=4).map(|i| lamp(i as f32).node(default())));
        app.update();
        assert_eq!(registered(&app), ids);
        assert_eq!(app.world().get::<EffectLightHandles>(a).unwrap().ids, ids[..2]);
        assert_eq!(app.world().get::<EffectLightHandles>(b).unwrap().ids, ids[2..]);
        let mut lights = app.world_mut().resource_mut::<LevelLights>();
        for dt in [0.0, 0.17, 0.09] {
            expected.advance_flicker(dt);
            lights.scene.manager.advance_flicker(dt);
            for &id in &ids {
                let actual = lights.scene.manager.light(id).unwrap().point().unwrap();
                let reference = expected.light(id).unwrap().point().unwrap();
                assert_eq!((actual.radius, actual.flicker), (reference.radius, reference.flicker));
            }
        }
    }

    #[test]
    fn replacing_scene_does_not_release_or_write_reused_ids() {
        let (mut app, _, [a, b]) = scene();
        let mut replacement = LevelLights::of_lamps(vec![], vec![], 3);
        let unrelated = replacement.scene.manager.add_model([
            lamp(42.0).node(default()),
            lamp(43.0).node(default()),
            lamp(44.0).node(default()),
        ]);
        assert_eq!(registered(&app)[..3], unrelated);
        app.insert_resource(replacement);
        app.world_mut().despawn(a);
        app.update();
        assert_eq!(registered(&app).len(), 5);
        assert_eq!(
            app.world()
                .resource::<LevelLights>()
                .scene
                .manager
                .light(unrelated[2])
                .unwrap()
                .point()
                .unwrap()
                .radius,
            44.0
        );
        app.world_mut().despawn(b);
        assert_eq!(registered(&app), unrelated);
    }

    #[test]
    fn empty_lights_missing_root_and_simultaneous_disposals_unregister() {
        let (mut app, root, [a, b]) = scene();
        app.world_mut().get_mut::<VisualEffect>(a).unwrap().lights.clear();
        app.update();
        assert_eq!(registered(&app).len(), 2);
        app.world_mut().entity_mut(root).remove::<LevelRoot>();
        app.update();
        assert!(registered(&app).is_empty());
        app.world_mut().entity_mut(root).insert(LevelRoot);
        app.world_mut()
            .get_mut::<VisualEffect>(a)
            .unwrap()
            .lights
            .push(lamp(5.0));
        app.update();
        assert_eq!(registered(&app).len(), 3);
        app.world_mut().despawn(a);
        app.world_mut()
            .entity_mut(b)
            .insert(VisualEffect::bare(default(), root));
        app.update();
        assert!(registered(&app).is_empty());
    }
}
