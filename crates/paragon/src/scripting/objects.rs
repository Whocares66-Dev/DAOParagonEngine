//! Each object's entity: [`ScriptObject`] names the object of the script world an entity draws, and its hooks keep
//! [`ObjectEntities`], the one index from an object's id to its entity, which every lookup by id reads ([`Objects`]).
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
