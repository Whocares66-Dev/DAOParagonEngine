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
/// gone (`RemoveLights` 0x00465190); in between each takes its node's place, its live colour, radius and intensity, and
/// the priority mark once its owner is a cutscene's actor.
pub(crate) fn light_effects(
    lights: Option<ResMut<LevelLights>>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    cut: Query<&CutLight>,
    globals: Query<&GlobalTransform>,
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
        let cut = cut.get(effect.owner).ok();
        for (light, &id) in effect.lights.iter_mut().zip(&joined.ids) {
            if let Some(cut) = cut {
                light.apply_cut(&cut.0, &effect.bound);
            }
            let Some(node) = manager.light_mut(id) else { continue };
            light.write_into(node, place_of(light.item, light.copy));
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
