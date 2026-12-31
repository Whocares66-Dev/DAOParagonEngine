//! Apply the scene fade (CCObject::UpdateFade 0x00695A90, AnimBase::ApplyModelOpacity
//! 0x00A61280). Door materials include the open alpha in fade_placeables. Playback
//! belongs to creature::pose_gate, which also handles cutscene and paralysis state.

use super::objects::Draws;
use crate::render::material_fade::{FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use crate::world::doors::PlaceableRest;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::world::ActiveModule;
use paragon_core::world::state::object::model_state::ModelState;

/// On an object whose model the scene has faded: the alpha last written to its parts, which are given back their own
/// materials when it is 1 again.
#[derive(Component)]
pub(crate) struct SceneFaded(f32);

pub(super) fn scene_model(
    module: Option<Res<ActiveModule>>,
    mut commands: Commands,
    drawings: Query<(Entity, &Draws, Option<&SceneFaded>), Without<PlaceableRest>>,
    objects: Query<(&ModelState, Option<&CreatureData>)>,
    children: Query<&Children>,
    mut meshes: Query<&mut PathMaterials>,
    mut assets: FadeAssets,
) {
    if module.is_none() {
        return;
    }
    for (entity, draws, faded) in &drawings {
        let Ok((model, creature)) = objects.get(draws.0) else {
            continue;
        };
        // Out-of-scene entities are already hidden by `show_active` (`Visibility::Hidden`). Skip cloning
        // materials at alpha 0.0 and release any prior fade override so distant/inactive creatures do not hold
        // thousands of cloned `DaoCharacter` assets and `CameraFaded`/`FadeoutObject` components.
        let alpha = if !model.scene.listed() {
            1.0
        } else if creature.is_some_and(|c| c.decay.fade.is_some()) {
            // The corpse fade owns the materials while its alpha is stored.
            continue;
        } else {
            model.draw_alpha()
        };
        let last = faded.map(|f| f.0);
        if !paragon_core::game::performing::scene_fade_needs_write(alpha, last) {
            continue;
        }
        for part in children.iter_descendants(entity) {
            if let Ok(mut materials) = meshes.get_mut(part) {
                assets.set_grouped(&mut commands, part, entity, &mut materials, alpha, FadeMode::Model);
            }
        }
        if alpha >= 1.0 {
            commands.entity(entity).try_remove::<SceneFaded>();
        } else {
            commands.entity(entity).try_insert(SceneFaded(alpha));
        }
    }
}
