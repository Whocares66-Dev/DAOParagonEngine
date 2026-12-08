use super::PlaceableRest;
use crate::render::material_fade::{CameraFaded, FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use crate::scripting::Draws;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::party::PartyData;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::collections::VecDeque;

/// The doors written again as a conversation or a cutscene begins or ends (`GameModeController::ShowRoofsForScene`
/// 0x006403F0, which the two modes' entry and leaving call): core's `show_doors_for_scene` at each edge of the game
/// mode's being a conversation or a cutscene.
pub(crate) fn show_doors_for_scene(
    install: Option<Res<crate::world::level::Install>>,
    mode: Option<Res<GameModeController>>,
    party: Option<Res<PartyData>>,
    table: Option<Res<Objects>>,
    objects: Query<&Object>,
    places: Query<&Place>,
    mut doors: Query<(&Object, &Place, &Placeable, Option<&Activity>, &mut ModelState)>,
    mut in_scene: Local<bool>,
) {
    use paragon_core::world::state::object::ObjectType;
    let (Some(install), Some(mode), Some(party), Some(table)) = (install, mode, party, table) else {
        return;
    };
    let now = matches!(
        mode.mode(),
        paragon_core::gui::GameMode::Dialog | paragon_core::gui::GameMode::Cutscene
    );
    if std::mem::replace(&mut *in_scene, now) == now {
        return;
    }
    let controlled = paragon_core::game::party::selection::controlled(&party);
    let Some(area) = table
        .entity(controlled)
        .and_then(|e| places.get(e).ok())
        .map(|p| p.area)
    else {
        return;
    };
    if table
        .entity(area)
        .and_then(|e| objects.get(e).ok())
        .is_none_or(|o| o.kind != ObjectType::Area)
    {
        return;
    }
    let data = crate::scripting::install_data::InstallData::new(&install.0, None);
    for (object, place, placeable, activity, mut model) in &mut doors {
        if place.area != area || object.kind != ObjectType::Placeable {
            continue;
        }
        let base_type = placeable
            .base_type
            .unwrap_or_else(|| paragon_core::tables::placeable_types::base_type(&data, model.appearance))
            & 0xFF;
        if base_type != paragon_core::world::objects::door::DOOR_BASE_TYPE {
            continue;
        }
        let blocks =
            paragon_core::world::objects::door::door_blocks_sight(Some(placeable), activity, Some(&model), Some(&data));
        // At entry doors are opaque; at exit their state supplies the open-door alpha again.
        let fade_scale = if !blocks && !now {
            paragon_core::world::objects::door::OPEN_DOOR_ALPHA
        } else {
            1.0
        };
        if model.fade_scale != fade_scale {
            model.fade_scale = fade_scale;
        }
    }
}

/// Each drawn placeable's alpha read from the rules ([`fade_placeables`] gives it to the meshes): the scene's fade
/// times the object's one fade scale, which the door's open alpha and the alpha effects both write. The model's alpha,
/// `UpdateFade` 0x00695A90 times the fade scale `SetFadeScale` (0x00699F60) keeps, which `UpdateDoorCollision`
/// (0x0074E850) writes through slot 0x5C.
pub(crate) fn placeable_alphas(
    world: &paragon_core::world::World,
    placeables: &Query<(Entity, &Draws), With<PlaceableRest>>,
    ids: &Query<&ObjectId>,
    alphas: &mut Vec<(Entity, f32)>,
) {
    alphas.extend(placeables.iter().filter_map(|(entity, drawn)| {
        let id = drawn.id_in(ids)?;
        Some((entity, paragon_core::world::objects::scene::draw_alpha(world, id)))
    }));
}

#[derive(SystemParam)]
pub(crate) struct FadePlaceables<'w, 's> {
    commands: Commands<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    meshes: Query<'w, 's, (&'static mut PathMaterials, Option<&'static CameraFaded>)>,
    assets: FadeAssets<'w>,
    given: Local<'s, HashMap<Entity, f32>>,
}

/// Each drawn placeable's alpha ([`placeable_alphas`]) given to its meshes where it changed.
pub(crate) fn fade_placeables(
    mut access: ParamSet<(&World, super::FadePlaceables)>,
    table: Option<Res<Objects>>,
    placeables: Query<(Entity, &Draws), With<PlaceableRest>>,
    ids: Query<&ObjectId>,
    mut alphas: Local<Vec<(Entity, f32)>>,
    mut descendants: Local<VecDeque<Entity>>,
) {
    if table.is_none() {
        return;
    }
    super::placeable_alphas(
        paragon_core::world::World::from_ecs(access.p0()),
        &placeables,
        &ids,
        &mut alphas,
    );
    let FadePlaceables {
        mut commands,
        children,
        mut meshes,
        mut assets,
        mut given,
    } = access.p1();
    for (entity, alpha) in alphas.drain(..) {
        if given.get(&entity).copied().unwrap_or(1.0) == alpha {
            continue;
        }
        crate::world::rooms::for_each_descendant(&children, &mut descendants, entity, |part| {
            if let Ok((mut materials, faded)) = meshes.get_mut(part) {
                assets.set(&mut commands, part, &mut materials, faded, alpha, FadeMode::Model);
            }
        });
        given.insert(entity, alpha);
    }
}
