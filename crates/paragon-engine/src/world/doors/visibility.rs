use super::PlaceableRest;
use crate::render::material_fade::{FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use crate::scripting::Draws;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game_modes::roof_fade::ShowRoofsForScene;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::collections::VecDeque;

/// The host's reader of core's `ShowRoofsForScene` message: for each, it runs core's doors' side of
/// `GameModeController::ShowRoofsForScene` (0x006403F0), `paragon_core::world::objects::door::show_doors_for_scene`,
/// where a conversation or a cutscene calls it (`GameModeDialog::BeginConversation` 0x006913E0 at its first line,
/// `GameModeCutscene::Enter` 0x00692980, and their leaves).
pub(crate) fn doors_on_show_roofs_for_scene(
    install: Option<Res<crate::world::level::Install>>,
    mut scenes: MessageReader<ShowRoofsForScene>,
    mut commands: Commands,
) {
    let Some(install) = install else {
        scenes.clear();
        return;
    };
    for &ShowRoofsForScene { restore } in scenes.read() {
        let install = install.0.clone();
        commands.queue(move |world: &mut World| {
            let rules = paragon_core::world::World::from_ecs_mut(world);
            crate::scripting::install_data::with_install_data(rules, &install, |f| {
                paragon_core::world::objects::door::show_doors_for_scene(&mut f.game, restore);
            });
        });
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
        let alpha = model.map_or(1.0, ModelState::draw_alpha);
        if applied.0 == alpha && (alpha == 1.0 || !applied.is_changed()) {
            continue;
        }
        crate::world::rooms::for_each_descendant(&children, &mut descendants, entity, |part| {
            if let Ok(mut materials) = meshes.get_mut(part) {
                assets.set_grouped(&mut commands, part, entity, &mut materials, alpha, FadeMode::Model);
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

    /// When a conversation's mode is entered, an open door shall keep its open alpha until the conversation shows its
    /// first line, which shows the roofs for the scene and draws the door opaque. [GameModeDialog::BeginConversation
    /// 0x006913E0 calls GameModeController::ShowRoofsForScene 0x006403F0; the dialog mode's entry does not]
    #[test]
    fn an_open_door_turns_opaque_at_the_conversations_first_line_not_its_mode() {
        use paragon_core::world::objects::door::{DOOR_BASE_TYPE, OPEN_DOOR_ALPHA};
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        app.add_message::<ShowRoofsForScene>()
            .insert_resource(crate::world::level::Install(install))
            .add_systems(PostUpdate, doors_on_show_roofs_for_scene);
        let w = paragon_core::world::World::install(app.world_mut());
        let area = w.add(ObjectType::Area, "hall", "", w.module(), default());
        let hero = w.hero();
        w.put_in_area(hero, area);
        paragon_core::game::party::selection::set_selection(w, hero, false);
        let gate = w.add(ObjectType::Placeable, "gate", "", area, default());
        w.placeable_mut(gate).unwrap().base_type = Some(DOOR_BASE_TYPE);
        w.activity_mut(gate).unwrap().active = false;
        w.model_state_mut(gate).unwrap().fade_scale = OPEN_DOOR_ALPHA;
        w.game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Dialog);
        let gate = w.entity_of(gate).unwrap();
        let fade = |app: &App| app.world().get::<ModelState>(gate).unwrap().fade_scale;
        app.update();
        assert_eq!(fade(&app), OPEN_DOOR_ALPHA, "the mode alone");
        app.world_mut().write_message(ShowRoofsForScene { restore: false });
        app.update();
        assert_eq!(fade(&app), 1.0, "the first line");
    }
}
