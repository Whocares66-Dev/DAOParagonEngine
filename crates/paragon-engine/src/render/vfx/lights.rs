//! The effects' lights in the scene: each running effect's point lights ("nplt") join the scene's light manager as the
//! effect starts, are given the values the effect's clips and a cutscene write each frame, and leave as it ends. Which
//! drawn thing holds which of them is the manager's choice (render/lights.rs).

use crate::render::vfx::playing::{VisualEffect, node_of};
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use crate::world::level::lights::LevelLights;
use bevy::platform::collections::HashMap;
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
#[derive(Default)]
pub(crate) struct EffectLights(HashMap<Entity, JoinedLights>);

struct JoinedLights {
    ids: Vec<LightId>,
    running: bool,
}

/// The effects' lights as the scene has them this frame: an effect's lights join as it is first seen (`AddLights`
/// 0x00464E30; their waves are made then, as `Instantiate` 0x0055FAC0 makes them with the node) and leave when it is
/// gone (`RemoveLights` 0x00465190); in between each takes its node's place, its live colour, radius and intensity, its
/// owner's visibility (`CRoom::Show` 0x005D2360 / `CCObject::ApplyShownInRoomFlag` 0x0069A7A0 via `InheritedVisibility`
/// on `effect.root`), and the priority mark once its owner is a cutscene's actor.
pub(crate) fn light_effects(
    lights: Option<ResMut<LevelLights>>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    cut: Query<&CutLight>,
    globals: Query<&GlobalTransform>,
    visibility: Query<&InheritedVisibility>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut joined: Local<EffectLights>,
) {
    let (Some(mut lights), Ok(root)) = (lights, roots.single()) else {
        joined.0.clear();
        return;
    };
    let manager = &mut lights.scene.manager;
    let to_level = root.affine().inverse();
    for (entity, mut effect) in &mut effects {
        let effect = &mut *effect;
        if effect.lights.is_empty() {
            continue;
        }
        let (nodes, extra) = (&effect.nodes, &effect.extra_nodes);
        let place_of = |item, copy| {
            node_of(nodes, extra, item, copy)
                .and_then(|n| globals.get(n).ok())
                .map_or(Vec3::ZERO, |g| to_level.transform_point3(g.translation()))
                .core()
        };
        let joined = joined.0.entry(entity).or_insert_with(|| JoinedLights {
            ids: manager.add_model(effect.lights.iter().map(|l| l.node(place_of(l.item, l.copy)))),
            running: false,
        });
        joined.running = true;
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
    joined.0.retain(|_, joined| {
        let running = std::mem::take(&mut joined.running);
        if !running {
            manager.remove_model(&joined.ids);
        }
        running
    });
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
                &mut meshes,
                Arc::new(EffectAsset::default()),
                owner,
                &[],
                level_root,
                None,
                1.0,
                None,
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
                &mut meshes,
                Arc::new(EffectAsset::default()),
                target,
                &[],
                level_root,
                None,
                1.0,
                None,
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
}
