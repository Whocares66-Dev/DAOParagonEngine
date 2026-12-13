use super::PlaceableRest;
use crate::render::material_fade::{FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use crate::scripting::Draws;
use bevy::ecs::system::SystemParam;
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
            paragon_core::world::objects::door::door_blocks_sight(Some(placeable), activity, Some(&model), &data);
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

/// A new model starts opaque. The component lives with its drawing through all fade transitions.
#[derive(Component)]
pub(crate) struct AppliedPlaceableAlpha(f32);

impl Default for AppliedPlaceableAlpha {
    fn default() -> Self {
        Self(1.0)
    }
}

/// Material insertion or attaching a built subtree can introduce opaque meshes under a
/// faded drawing. Invalidate just that drawing, leaving propagation in the camera fade pass.
pub(super) fn material_attached(
    insert: On<Insert<(PathMaterials, ChildOf)>>,
    parts: Query<(), Or<(With<PathMaterials>, With<Children>)>>,
    parents: Query<&ChildOf>,
    mut applied: Query<&mut AppliedPlaceableAlpha>,
) {
    if !parts.contains(insert.entity) {
        return;
    }
    for parent in parents.iter_ancestors(insert.entity) {
        if let Ok(mut alpha) = applied.get_mut(parent) {
            if alpha.0 != 1.0 {
                alpha.set_changed();
            }
            break;
        }
    }
}

#[derive(SystemParam)]
pub(crate) struct FadePlaceables<'w, 's> {
    commands: Commands<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    meshes: Query<'w, 's, &'static mut PathMaterials>,
    assets: FadeAssets<'w>,
}

/// Each drawn placeable's alpha given to its meshes where it changed.
pub(crate) fn fade_placeables(
    fade: super::FadePlaceables,
    table: Option<Res<Objects>>,
    mut placeables: Query<(Entity, &Draws, &mut AppliedPlaceableAlpha), With<PlaceableRest>>,
    models: Query<Option<&ModelState>, With<ObjectId>>,
    mut descendants: Local<VecDeque<Entity>>,
) {
    if table.is_none() {
        return;
    }
    let FadePlaceables {
        mut commands,
        children,
        mut meshes,
        mut assets,
    } = fade;
    for (entity, drawn, mut applied) in &mut placeables {
        let Ok(model) = models.get(drawn.0) else { continue };
        let alpha = model.map_or(1.0, |c| c.scene.alpha() * c.fade_scale);
        if applied.0 == alpha && (alpha == 1.0 || !applied.is_changed()) {
            continue;
        }
        crate::world::rooms::for_each_descendant(&children, &mut descendants, entity, |part| {
            if let Ok(mut materials) = meshes.get_mut(part) {
                assets.set(&mut commands, part, &mut materials, alpha, FadeMode::Model);
            }
        });
        applied.0 = alpha;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::{character::DaoCharacter, static_mesh::DaoStatic};
    use crate::render::material_fade::CameraFaded;
    use crate::render::render_path::Vanilla;
    use paragon_core::world::state::object::ObjectType;

    fn mesh(world: &mut World, parent: Entity) -> Entity {
        world
            .spawn((ChildOf(parent), PathMaterials::new(Vanilla::Static(default()), None)))
            .id()
    }

    #[test]
    fn placeable_alpha_tracks_the_drawing_and_late_materials() {
        let mut app = App::new();
        app.init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .add_observer(material_attached)
            .add_systems(PostUpdate, fade_placeables);
        let w = paragon_core::world::World::install(app.world_mut());
        let id = w.add(ObjectType::Placeable, "door", "door", w.module(), default());
        let object = w.entity_of(id).unwrap();
        let drawing = app.world_mut().spawn((Draws(object), PlaceableRest(default()))).id();
        let part = mesh(app.world_mut(), drawing);
        let changed = |app: &App| {
            app.world()
                .entity(part)
                .get_ref::<PathMaterials>()
                .unwrap()
                .last_changed()
        };
        let initial = changed(&app);
        app.update();
        assert_eq!(changed(&app), initial);
        assert!(app.world().get::<CameraFaded>(part).is_none());

        let mut model = app.world_mut().get_mut::<ModelState>(object).unwrap();
        model.scene.set_alpha(0.5);
        model.fade_scale = 0.5;
        app.update();
        assert_eq!(app.world().get::<AppliedPlaceableAlpha>(drawing).unwrap().0, 0.25);
        assert!(app.world().get::<CameraFaded>(part).is_some());
        let faded = changed(&app);
        app.update();
        assert_eq!(changed(&app), faded);

        let branch = app.world_mut().spawn(ChildOf(drawing)).id();
        let late = mesh(app.world_mut(), branch);
        let subtree = app.world_mut().spawn_empty().id();
        let attached = mesh(app.world_mut(), subtree);
        app.world_mut().entity_mut(subtree).insert(ChildOf(branch));
        app.update();
        for entity in [late, attached] {
            assert!(app.world().get::<CameraFaded>(entity).is_some());
        }

        app.world_mut().despawn(drawing);
        assert!(app.world().get::<AppliedPlaceableAlpha>(drawing).is_none());
        let replacement = app.world_mut().spawn((Draws(object), PlaceableRest(default()))).id();
        let fresh = mesh(app.world_mut(), replacement);
        app.update();
        assert!(app.world().get::<CameraFaded>(fresh).is_some());
        let mut model = app.world_mut().get_mut::<ModelState>(object).unwrap();
        model.scene.set_alpha(1.0);
        model.fade_scale = 1.0;
        app.update();
        assert!(app.world().get::<CameraFaded>(fresh).is_none());
        assert_eq!(app.world().get::<AppliedPlaceableAlpha>(replacement).unwrap().0, 1.0);
    }
}
