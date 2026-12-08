//! Placeable room flags and tints.

use super::{RoomVisibility, for_each_descendant};
use crate::movement::ground::Ground;
use crate::render::material::{character::DaoCharacter, static_mesh::DaoStatic};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::scripting::Draws;
use bevy::ecs::system::{Deferred, SystemBuffer, SystemMeta, SystemParam};
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;
use paragon_core::world::state::object::ObjectType;
use paragon_core::world::state::object_table::ObjectId;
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

/// Finds drawn placeables' rooms on the world clock and schedules the core client update before tinting.
pub(super) fn placeable_ai_updates(
    world: &World,
    drawings: Query<(Entity, &Draws)>,
    ids: Query<&ObjectId>,
    mut updates: Deferred<PlaceableUpdates>,
) {
    if !crate::scripting::rules::has_rules(world)
        || !world.contains_resource::<RoomVisibility>()
        || !world.contains_resource::<Assets<DaoStatic>>()
        || !world.contains_resource::<Assets<DaoCharacter>>()
    {
        return;
    }
    let rules = paragon_core::world::World::from_ecs(world);
    if !rules.world_runs() {
        return;
    }
    let ground = Ground::walk_of(world);
    updates.0.extend(drawings.iter().filter_map(|(entity, drawn)| {
        let id = drawn.id_in(&ids)?;
        rules.get(id).filter(|o| o.kind == ObjectType::Placeable)?;
        let door = rules
            .place(id)
            .and_then(|place| rules.area_rooms(place.area))
            .is_some_and(|rooms| rooms.is_door(id));
        let room = ground.and_then(|g| g.room_of(rules, id));
        Some(PlaceableUpdate { entity, id, door, room })
    }));
}

struct PlaceableUpdate {
    entity: Entity,
    id: u32,
    door: bool,
    room: Option<i32>,
}

#[derive(Default)]
pub(super) struct PlaceableUpdates(Vec<PlaceableUpdate>);

impl SystemBuffer for PlaceableUpdates {
    fn apply(&mut self, _meta: &SystemMeta, world: &mut World) {
        apply_placeable_updates(world, self.0.drain(..));
    }

    fn queue(&mut self, _meta: &SystemMeta, mut world: DeferredWorld) {
        if !self.0.is_empty() {
            let updates = std::mem::take(&mut self.0);
            world
                .commands()
                .queue(move |world: &mut World| apply_placeable_updates(world, updates.into_iter()));
        }
    }
}

fn apply_placeable_updates(world: &mut World, updates: impl ExactSizeIterator<Item = PlaceableUpdate>) {
    // The core rule reads room visibility while it writes object components through the rules world.
    // Keep the resource entry in place so lending out its value does not reset Bevy's change ticks.
    struct VisibilityRead<'w> {
        world: &'w mut World,
        visibility: RoomVisibility,
    }

    impl Drop for VisibilityRead<'_> {
        fn drop(&mut self) {
            *self.world.resource_mut::<RoomVisibility>().bypass_change_detection() =
                std::mem::take(&mut self.visibility);
        }
    }

    if updates.len() == 0 {
        return;
    }
    let visibility = std::mem::take(world.resource_mut::<RoomVisibility>().bypass_change_detection());
    let scope = VisibilityRead { world, visibility };
    let rules = paragon_core::world::World::from_ecs_mut(scope.world);
    for PlaceableUpdate { entity, id, door, room } in updates {
        if let Some(alpha) =
            paragon_core::world::objects::placeables::placeable_ai_update(rules, &scope.visibility, id, door, room)
        {
            rules
                .ecs_mut()
                .resource_mut::<PlaceableAlphas>()
                .0
                .push((entity, alpha));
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
        let mut world = World::new();
        paragon_core::world::World::install(&mut world);
        world.insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility {
            level: "test".to_owned(),
            ..default()
        }));
        let before = world.resource_ref::<RoomVisibility>().last_changed();
        world.increment_change_tick();

        apply_placeable_updates(
            &mut world,
            [PlaceableUpdate {
                entity: Entity::PLACEHOLDER,
                id: paragon_core::scripting::value::OBJECT_INVALID,
                door: false,
                room: None,
            }]
            .into_iter(),
        );

        let visibility = world.resource_ref::<RoomVisibility>();
        assert_eq!(visibility.last_changed(), before);
        assert_eq!(visibility.level, "test");
    }
}
