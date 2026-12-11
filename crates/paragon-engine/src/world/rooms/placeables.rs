//! Placeable room flags and tints.

use super::{RoomVisibility, for_each_descendant};
use crate::movement::ground::Ground;
use crate::render::glow::{GlowOwn, PartTintUpdate, apply_part_tint};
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
    commands: Commands<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    meshes: Query<'w, 's, (&'static mut PathMaterials, Option<&'static mut GlowOwn>)>,
    instances: ResMut<'w, StaticInstances>,
    statics: ResMut<'w, Assets<DaoStatic>>,
    characters: ResMut<'w, Assets<DaoCharacter>>,
}

/// Finds drawn placeables' rooms on the world clock and applies the core client update directly before tinting.
#[allow(clippy::too_many_arguments)]
pub(super) fn placeable_ai_updates(
    mut alphas: ResMut<PlaceableAlphas>,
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
) {
    let (Some(table), Some(areas), Some(clock), Some(mode), Some(visibility), Some(_), Some(_)) =
        (table, areas, clock, mode, visibility, statics, characters)
    else {
        return;
    };
    if !mode.runs_world() || clock.world_held() || clock.paused() {
        return;
    }
    let ground = ground.as_deref().and_then(Ground::walk);
    for (entity, drawn) in &drawings {
        let (id, area_id, door, in_area, room) = {
            let Ok((&ObjectId(id), object, place, _, model, _)) = objects.get(drawn.0) else {
                continue;
            };
            if object.kind != ObjectType::Placeable {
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
            let room = ground.and_then(|g| g.room_of_parts(id, object, place, in_area, model, None));
            (id, area_id, door, in_area, room)
        };
        let _ = (id, area_id);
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
        mut commands,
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
            let Ok((mut materials, own)) = meshes.get_mut(part) else {
                return;
            };
            apply_part_tint(
                &mut commands,
                part,
                &mut materials,
                own,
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
}
