//! Each object's entity: [`ScriptObject`] names the object of the script world an entity draws, and its hooks keep
//! [`ObjectEntities`], the one index from an object's id to its entity, which every lookup by id reads ([`Objects`]);
//! [`despawn_destroyed`] lets the entity of an object the world destroyed go.
//!
//! An object has one entity: an area's level and the hero's walked entity are despawned before the next area's are made
//! (world/transition.rs `change_area`, save/savegame/loading.rs), a creature drawn again is despawned before it is drawn
//! (`redraw_changed`, `draw_made`'s body bag), and the hero redrawn keeps its entity (`redraw_hero`).

use bevy::ecs::lifecycle::HookContext;
use bevy::ecs::system::SystemParam;
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;
use std::collections::BTreeMap;

/// The object an entity is in the script world. Immutable, so that every change is an insert its hooks see and the index
/// ([`ObjectEntities`]) misses none: an entity that comes to draw another object (the hero's walked entity once the hero
/// is made again, `redraw_hero`) has the component inserted again.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(immutable, on_insert = index_object, on_discard = unindex_object)]
pub struct ScriptObject(pub u32);

/// Each object's entity, by the object's id, kept by [`ScriptObject`]'s hooks: an entity is in it from the insert of its
/// component to the component's removal or the entity's despawn. Read through [`Objects`].
#[derive(Resource, Default, Debug)]
pub struct ObjectEntities(BTreeMap<u32, Entity>);

impl ObjectEntities {
    /// The entity drawing the object, if one does.
    pub fn get(&self, id: u32) -> Option<Entity> {
        self.0.get(&id).copied()
    }
}

/// [`ScriptObject`]'s insert: the entity is the object's. A second entity for an id that has one is a fault of the
/// drawing (an object has one entity, the module's head), named in the log; the newer is the one found.
fn index_object(mut world: DeferredWorld, context: HookContext) {
    let entity = context.entity;
    let Some(&ScriptObject(id)) = world.get::<ScriptObject>(entity) else {
        return;
    };
    if world.get_resource::<ObjectEntities>().is_none() {
        // A world with no index yet (a test's, which has no ScriptPlugin): it is made, and the entity put in it, once the
        // insert's commands are applied, which an exclusive insert does before it returns.
        world.commands().queue(move |world: &mut World| {
            if world.get::<ScriptObject>(entity) == Some(&ScriptObject(id)) {
                world.get_resource_or_init::<ObjectEntities>().0.insert(id, entity);
            }
        });
        return;
    }
    if let Some(other) = world.resource_mut::<ObjectEntities>().0.insert(id, entity)
        && other != entity
    {
        warn!("object {id} is drawn by two entities, {other} and {entity}: the newer is the one found");
    }
}

/// [`ScriptObject`]'s removal or replacement (the entity despawned, the component taken off or inserted again): the entity
/// is no longer the object's. An older entry of another entity is left as it is.
fn unindex_object(mut world: DeferredWorld, context: HookContext) {
    let entity = context.entity;
    let Some(&ScriptObject(id)) = world.get::<ScriptObject>(entity) else {
        return;
    };
    if let Some(mut index) = world.get_resource_mut::<ObjectEntities>()
        && index.0.get(&id) == Some(&entity)
    {
        index.0.remove(&id);
    }
}

/// The index as a system reads it: an object's entity by its id. A world with no index has no object drawn.
#[derive(SystemParam)]
pub struct Objects<'w> {
    index: Option<Res<'w, ObjectEntities>>,
}

impl Objects<'_> {
    /// The entity drawing the object, if one does.
    pub fn entity(&self, id: u32) -> Option<Entity> {
        self.index.as_ref()?.get(id)
    }
}

/// The entity of each object the world destroyed since the last frame (`World::destroyed`, in the order destroyed) is
/// despawned, at the end of the frame of the destroy: every system of the frame has seen it (the visual effects' stops,
/// `start_effects`, find the destroyed owner's entity), and none of a later frame does. Until now nothing took the list,
/// and the entity stayed, hidden by `show_active` because the object was missing (`scene::drawn`).
///
/// The hero's walked entity ([`crate::world::level::hero::Player`]) is not despawned: a hero destroyed is made again at once
/// (`ResetForCharGen` 0x0069E120, `CreateHeroFromChargen` 0x0069DF10: the old deleted and a new one made), and the walked
/// entity draws the new one (`redraw_hero` inserts its [`ScriptObject`] again).
pub(crate) fn despawn_destroyed(
    mut commands: Commands,
    mut state: crate::scripting::rules::StateMut,
    objects: Objects,
    walked: Query<(), With<crate::world::level::hero::Player>>,
) {
    if state.destroyed.is_empty() {
        return;
    }
    for id in std::mem::take(&mut state.destroyed) {
        if let Some(entity) = objects.entity(id)
            && !walked.contains(entity)
        {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::rules;
    use paragon_core::math::Vec3;
    use paragon_core::world::state::object::ObjectType;

    fn index(app: &App) -> &ObjectEntities {
        app.world().resource::<ObjectEntities>()
    }

    /// While an entity has an object's [`ScriptObject`], the index shall answer that entity for the object's id; once the
    /// entity is despawned the id shall have none, and an entity spawned for the id after it shall be the one answered.
    #[test]
    fn the_index_follows_an_objects_entity_through_spawn_and_despawn() {
        let mut app = App::new();
        let first = app.world_mut().spawn(ScriptObject(7)).id();
        assert_eq!(index(&app).get(7), Some(first));
        app.world_mut().despawn(first);
        assert_eq!(index(&app).get(7), None);
        let second = app.world_mut().spawn(ScriptObject(7)).id();
        assert_eq!(index(&app).get(7), Some(second));
    }

    /// When an entity's [`ScriptObject`] is inserted again with another id (the hero's walked entity drawing the hero made
    /// again), the index shall answer the entity for the new id and nothing for the old; when the component is taken off,
    /// nothing for either.
    #[test]
    fn an_entity_that_draws_another_object_moves_in_the_index() {
        let mut app = App::new();
        app.init_resource::<ObjectEntities>();
        let walked = app.world_mut().spawn(ScriptObject(3)).id();
        app.world_mut().entity_mut(walked).insert(ScriptObject(4));
        assert_eq!(index(&app).get(3), None);
        assert_eq!(index(&app).get(4), Some(walked));
        app.world_mut().entity_mut(walked).remove::<ScriptObject>();
        assert_eq!(index(&app).get(4), None);
    }

    /// When an object is destroyed in a frame, its entity shall be gone at that frame's end, and every other object's
    /// entity kept; the hero's walked entity shall be kept when the hero is destroyed, for the hero made again.
    #[test]
    fn a_destroyed_objects_entity_is_gone_in_the_frame_of_the_destroy() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<ObjectEntities>()
            .add_systems(Last, despawn_destroyed);
        let (first, second, kept, hero) = {
            let w = rules::rules_mut(app.world_mut());
            let area = w.module();
            let first = w.add(ObjectType::Placeable, "first", "", area, Vec3::ZERO);
            let second = w.add(ObjectType::Placeable, "second", "", area, Vec3::ZERO);
            let kept = w.add(ObjectType::Placeable, "kept", "", area, Vec3::ZERO);
            (first, second, kept, w.hero())
        };
        let spawn = |app: &mut App, id: u32| app.world_mut().spawn(ScriptObject(id)).id();
        let (first_e, second_e, kept_e) = (spawn(&mut app, first), spawn(&mut app, second), spawn(&mut app, kept));
        let hero_e = app
            .world_mut()
            .spawn((ScriptObject(hero), crate::world::level::hero::Player))
            .id();
        app.add_systems(Update, move |world: &mut World| {
            for id in [second, first, hero] {
                rules::rules_mut(world).destroy(id);
            }
        });
        app.update();
        assert!(app.world().get_entity(first_e).is_err());
        assert!(app.world().get_entity(second_e).is_err());
        assert!(app.world().get_entity(kept_e).is_ok());
        assert!(app.world().get_entity(hero_e).is_ok());
        assert_eq!(index(&app).get(kept), Some(kept_e));
        assert!(rules::rules(app.world()).destroyed.is_empty());
    }

    /// What a system after the destroy found of the destroyed object's drawing, frame by frame.
    #[derive(Resource, Default)]
    struct Found(Vec<Option<Entity>>);

    /// When an object is destroyed in a frame, every system of that frame after the destroy shall still find its drawing by
    /// the object's id, and no system of the next frame shall: the visual effects' stops look the destroyed owner up so
    /// (render/vfx/start.rs `start_effects`; `RemoveEffectsOfObject` 0x0079EC20, called by `~CCObject` 0x0069A440).
    #[test]
    fn a_destroyed_owners_drawing_is_found_by_its_id_through_the_frame_of_the_destroy() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<ObjectEntities>()
            .init_resource::<Found>()
            .add_systems(Last, despawn_destroyed);
        let owner = {
            let w = rules::rules_mut(app.world_mut());
            let area = w.module();
            w.add(ObjectType::Placeable, "owner", "", area, Vec3::ZERO)
        };
        let drawing = app.world_mut().spawn(ScriptObject(owner)).id();
        let destroy_once = move |world: &mut World, mut done: Local<bool>| {
            if !*done {
                *done = true;
                rules::rules_mut(world).destroy(owner);
            }
        };
        let look_up = move |objects: Objects, mut found: ResMut<Found>| found.0.push(objects.entity(owner));
        app.add_systems(Update, (destroy_once, look_up).chain());
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Found>().0, [Some(drawing), None]);
    }
}
