//! Placeable room flags and tints.

use super::{RoomVisibility, for_each_descendant};
use crate::movement::ground::Ground;
use crate::render::material::{character::DaoCharacter, static_mesh::DaoStatic};
use crate::render::render_path::{PathMaterials, Vanilla};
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

/// What a placeable's darkness is given to: its meshes' materials.
#[derive(SystemParam)]
pub(super) struct PlaceableTint<'w, 's> {
    commands: Commands<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    meshes: Query<'w, 's, (&'static mut PathMaterials, Has<crate::render::glow::GlowOwn>)>,
    statics: ResMut<'w, Assets<DaoStatic>>,
    characters: ResMut<'w, Assets<DaoCharacter>>,
}

/// Finds drawn placeables' rooms on the world clock and applies the core client update directly before tinting.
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
        let Ok((_, _, _, has_standing, model, placeable)) = objects.get_mut(drawn.0) else {
            continue;
        };
        if let Some(alpha) = paragon_core::world::objects::placeables::placeable_ai_update_parts(
            &visibility.0,
            in_area,
            door,
            room,
            has_standing,
            model.map(Mut::into_inner),
            placeable.map(Mut::into_inner),
        ) {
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
            let copy = match &materials.vanilla {
                Vanilla::Static(h) => tint_asset(
                    &mut statics,
                    h,
                    own,
                    alpha,
                    |m| &m.params.tint,
                    |m, tint| {
                        m.params.tint = tint;
                    },
                )
                .map(Vanilla::Static),
                Vanilla::Character(h) => tint_asset(
                    &mut characters,
                    h,
                    own,
                    alpha,
                    |m| &m.params.tint,
                    |m, tint| {
                        m.params.tint = tint;
                    },
                )
                .map(Vanilla::Character),
                _ => None,
            };
            if let Some(copy) = copy {
                materials.vanilla = copy;
                commands.entity(part).insert(crate::render::glow::GlowOwn);
            }
        });
    }
}

fn tint_asset<A: Asset + Clone>(
    assets: &mut ResMut<Assets<A>>,
    handle: &Handle<A>,
    own: bool,
    alpha: f32,
    read: impl FnOnce(&A) -> &Vec4,
    write: impl FnOnce(&mut A, Vec4),
) -> Option<Handle<A>> {
    let asset = assets.get(handle)?;
    let current = *read(asset);
    let mut applied = current.truncate().extend(alpha).to_array();
    paragon_core::physics::object_node::set_tint_color(&mut applied);
    let changed = current.to_array().map(f32::to_bits) != applied.map(f32::to_bits);
    let tint = Vec4::from_array(applied);
    if !own {
        // Reserve a material for later glow or room updates even when the first tint already matches.
        let mut copy = asset.clone();
        write(&mut copy, tint);
        return Some(assets.add(copy));
    }
    if changed && let Some(mut asset) = assets.get_mut(handle) {
        write(&mut asset, tint);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeable_updates_leave_room_visibility_ticks_unchanged() {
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
        let before = app.world().resource_ref::<RoomVisibility>().last_changed();
        app.update();

        let visibility = app.world().resource_ref::<RoomVisibility>();
        assert_eq!(visibility.last_changed(), before);
        assert_eq!(visibility.level, "test");
    }
}
