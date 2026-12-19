//! Placeable room flags and tints.

use super::{RoomVisibility, for_each_descendant};
use crate::movement::ground::Ground;
use crate::render::glow::{PartTintUpdate, apply_part_tint};
use crate::render::material::{
    character::DaoCharacter,
    static_mesh::{DaoStatic, StaticInstances},
};
use crate::render::render_path::PathMaterials;
use crate::scripting::Draws;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::resources::AreaObjects;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState, place::Place};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_core::world::state::standing::Standing;
use paragon_core::world::state::timer::WorldClock;
use std::collections::VecDeque;

/// Tints handed from the core client rule to the renderer, reusing their storage each frame.
#[derive(Resource, Default)]
pub(super) struct PlaceableAlphas(Vec<(Entity, f32)>);

/// What a placeable's darkness is given to: its meshes' per-instance rows or materials.
#[derive(SystemParam)]
pub(super) struct PlaceableTint<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    meshes: Query<'w, 's, &'static mut PathMaterials>,
    instances: ResMut<'w, StaticInstances>,
    statics: ResMut<'w, Assets<DaoStatic>>,
    characters: ResMut<'w, Assets<DaoCharacter>>,
}

/// A placeable's `CCPlaceable::AIUpdate` (0x0074D8C0) asked at once by a caller outside the world's pass: a script cut's
/// state 2 for each placeable it bound (`CutscenePlayer::Update` 0x007E3D30, `AIUpdate(0)` after every bound object is
/// shown), which runs whatever the mode, so a placeable in a room never seen is hidden again.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct AiUpdateNow(pub(crate) u32);

/// Finds drawn placeables' rooms on the world clock and applies the core client update directly before tinting; with
/// the world's pass not running, only the placeables asked for at once ([`AiUpdateNow`]).
#[allow(clippy::too_many_arguments)]
pub(super) fn placeable_ai_updates(
    mut alphas: ResMut<PlaceableAlphas>,
    mut asked: MessageReader<AiUpdateNow>,
    drawings: Query<(Entity, &Draws)>,
    mut objects: Query<(
        &ObjectId,
        &Object,
        Option<&Place>,
        Has<Standing>,
        Option<&mut ModelState>,
        Option<&mut Placeable>,
    )>,
    table: Option<Res<Objects>>,
    areas: Option<Res<AreaObjects>>,
    ground: Option<Res<Ground>>,
    clock: Option<Res<WorldClock>>,
    mode: Option<Res<GameModeController>>,
    visibility: Option<Res<RoomVisibility>>,
    statics: Option<Res<Assets<DaoStatic>>>,
    characters: Option<Res<Assets<DaoCharacter>>>,
    mut now: Local<Vec<u32>>,
) {
    let (Some(table), Some(areas), Some(clock), Some(mode), Some(visibility), Some(_), Some(_)) =
        (table, areas, clock, mode, visibility, statics, characters)
    else {
        return;
    };
    now.clear();
    now.extend(asked.read().map(|a| a.0));
    // `CCPlaceable::AIUpdate` is slot 0x160 of `ClientAIMaster::Update`'s walk (0x0064A2D0), which the mode's slot +0x48
    // and the stopped byte (app +0x100, the test at 0x0064A2FC) gate, not the pause flag or a cut's hold by themselves.
    let runs = mode.runs_world() && !clock.world_clocks_stopped();
    if !runs && now.is_empty() {
        return;
    }
    let ground = ground.as_deref();
    for (entity, drawn) in &drawings {
        let (door, in_area, room) = {
            let Ok((&ObjectId(id), object, place, _, model, placeable)) = objects.get(drawn.0) else {
                continue;
            };
            if object.kind != ObjectType::Placeable || (!runs && !now.contains(&id)) {
                continue;
            }
            let Some(place) = place else {
                continue;
            };
            let area_id = place.area;
            let in_area = table
                .entity(area_id)
                .and_then(|e| objects.get(e).ok())
                .is_some_and(|(_, area_obj, ..)| area_obj.kind == ObjectType::Area);
            let door = areas.rooms(area_id).is_some_and(|rooms| rooms.is_door(id));
            // Doors use the two rooms they connect, never the room under the door itself.
            let room = if door {
                None
            } else {
                ground.and_then(|g| g.room_of_parts(id, object, place, in_area, model, None, placeable))
            };
            (door, in_area, room)
        };
        let Ok((_, _, _, has_standing, mut model, mut placeable)) = objects.get_mut(drawn.0) else {
            continue;
        };
        let prev_shown = model.as_deref().map(|m| m.shown_in_room);
        let prev_seen = placeable.as_deref().map(|p| p.rooms.seen);
        let alpha = paragon_core::world::objects::placeables::placeable_ai_update_parts(
            &visibility.0,
            in_area,
            door,
            room,
            has_standing,
            model.as_mut().map(Mut::bypass_change_detection),
            placeable.as_mut().map(Mut::bypass_change_detection),
        );
        if let Some(mut m) = model
            && prev_shown != Some(m.shown_in_room)
        {
            m.set_changed();
        }
        if let Some(mut p) = placeable
            && (alpha.is_some() || prev_seen != Some(p.rooms.seen))
        {
            p.set_changed();
        }
        if let Some(alpha) = alpha {
            alphas.0.push((entity, alpha));
        }
    }
}

/// Apply the client pass's tints with ordinary ECS access to the renderer.
pub(super) fn tint_placeables(
    mut alphas: ResMut<PlaceableAlphas>,
    tint: Option<PlaceableTint>,
    mut descendants: Local<VecDeque<Entity>>,
) {
    if alphas.0.is_empty() {
        return;
    }
    let Some(PlaceableTint {
        children,
        mut meshes,
        mut instances,
        mut statics,
        mut characters,
    }) = tint
    else {
        alphas.0.clear();
        return;
    };
    for (entity, alpha) in alphas.0.drain(..) {
        for_each_descendant(&children, &mut descendants, entity, |part| {
            let Ok(mut materials) = meshes.get_mut(part) else {
                return;
            };
            apply_part_tint(
                &mut materials,
                &mut instances,
                &mut statics,
                &mut characters,
                PartTintUpdate::Darkness(alpha),
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeable_updates_leave_room_visibility_and_unchanged_model_ticks_unchanged() {
        let mut app = App::new();
        let world = app.world_mut();
        paragon_core::world::World::install(world);
        let rules = paragon_core::world::World::from_ecs_mut(world);
        rules
            .game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);
        let id = rules.add(
            ObjectType::Placeable,
            "test",
            "test",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        let target = rules.entity_of(id).expect("a placed object");
        world.spawn(Draws(target));
        app.init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<PlaceableAlphas>()
            .add_message::<AiUpdateNow>()
            .insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility {
                level: "test".to_owned(),
                ..default()
            }))
            .add_systems(Update, placeable_ai_updates);
        app.update();
        let vis_before = app.world().resource_ref::<RoomVisibility>().last_changed();
        let model_before = app
            .world()
            .entity(target)
            .get_ref::<ModelState>()
            .map(|r| r.last_changed());
        let placeable_before = app
            .world()
            .entity(target)
            .get_ref::<Placeable>()
            .map(|r| r.last_changed());

        // Second idle frame must not mark RoomVisibility, ModelState, or Placeable changed.
        app.update();

        let visibility = app.world().resource_ref::<RoomVisibility>();
        assert_eq!(visibility.last_changed(), vis_before);
        assert_eq!(
            app.world()
                .entity(target)
                .get_ref::<ModelState>()
                .map(|r| r.last_changed()),
            model_before
        );
        assert_eq!(
            app.world()
                .entity(target)
                .get_ref::<Placeable>()
                .map(|r| r.last_changed()),
            placeable_before
        );
        assert_eq!(visibility.level, "test");
    }

    /// A script cut's state 2 asks a bound placeable's `AIUpdate(0)` (`CCPlaceable::AIUpdate` 0x0074D8C0) while the
    /// cutscene mode runs no world pass: the placeable asked is updated at once, hidden where it has no room seen; one
    /// not asked is left.
    #[test]
    fn a_placeable_asked_at_once_is_updated_while_the_world_is_held() {
        let mut app = App::new();
        let world = app.world_mut();
        paragon_core::world::World::install(world);
        let rules = paragon_core::world::World::from_ecs_mut(world);
        rules
            .game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Cutscene);
        let none = paragon_core::scripting::value::OBJECT_INVALID;
        let asked = rules.add(ObjectType::Placeable, "a", "a", none, paragon_core::math::Vec3::ZERO);
        let left = rules.add(ObjectType::Placeable, "l", "l", none, paragon_core::math::Vec3::ZERO);
        for id in [asked, left] {
            paragon_core::world::creature::room_visibility::set_shown_in_room(rules, id, true);
        }
        let targets = [asked, left].map(|id| rules.entity_of(id).expect("a placed object"));
        for target in targets {
            world.spawn(Draws(target));
        }
        app.init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<PlaceableAlphas>()
            .add_message::<AiUpdateNow>()
            .insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility::default()))
            .add_systems(Update, placeable_ai_updates);
        app.world_mut().write_message(AiUpdateNow(asked));
        app.update();
        let shown = |app: &App, target| app.world().get::<ModelState>(target).unwrap().shown_in_room;
        assert!(!shown(&app, targets[0]), "updated: its rooms never seen");
        assert!(shown(&app, targets[1]), "not asked: the held world leaves it");
    }

    /// `CCPlaceable::AIUpdate` (0x0074D8C0) is slot 0x160 of `ClientAIMaster::Update`'s walk (0x0064A2D0), which the
    /// stopped byte (app +0x100, the test at 0x0064A2FC) holds: a placeable is left while the pause stops the clocks,
    /// and updated once a cut's leave has let them go (`GameModeCutscene::Leave` 0x00692450 at 0x006925F5) with the
    /// pause flag still set.
    #[test]
    fn the_worlds_pass_updates_placeables_by_the_stopped_byte_and_not_by_the_pause_flag() {
        let mut app = App::new();
        let world = app.world_mut();
        paragon_core::world::World::install(world);
        let rules = paragon_core::world::World::from_ecs_mut(world);
        rules
            .game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);
        let none = paragon_core::scripting::value::OBJECT_INVALID;
        let id = rules.add(ObjectType::Placeable, "p", "p", none, paragon_core::math::Vec3::ZERO);
        paragon_core::world::creature::room_visibility::set_shown_in_room(rules, id, true);
        assert!(rules.set_paused(true, false));
        let target = rules.entity_of(id).expect("a placed object");
        world.spawn(Draws(target));
        app.init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<PlaceableAlphas>()
            .add_message::<AiUpdateNow>()
            .insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility::default()))
            .add_systems(Update, placeable_ai_updates);
        let shown = |app: &App| app.world().get::<ModelState>(target).unwrap().shown_in_room;
        app.update();
        assert!(shown(&app), "paused: the stopped clocks leave it");

        // A cut entered and left under the pause: its leave starts the clocks, the pause flag standing.
        let mut clock = app.world_mut().resource_mut::<WorldClock>();
        clock.set_held(true);
        clock.set_held(false);
        assert!(clock.paused() && !clock.world_clocks_stopped());
        app.update();
        assert!(!shown(&app), "updated: its rooms never seen");
    }
}
