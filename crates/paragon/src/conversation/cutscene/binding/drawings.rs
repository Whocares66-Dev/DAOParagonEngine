use crate::scripting::Draws;
use bevy::ecs::error::ignore;
use bevy::ecs::system::{Command, EntityCommand, SystemParam};
use bevy::ecs::world::CommandQueue;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// `write` made on `entity` as `queue` is applied, passed by where the entity is gone, as `Commands`' `try_` and
/// silenced writes are: a bind's and a release's writes to the app are queued beside the rules they interleave with,
/// which hold the whole world while they run (plan-b2c section 4: a host's commands by an owned queue applied after the
/// call).
pub(crate) fn on_entity(queue: &mut CommandQueue, entity: Entity, write: impl FnOnce(EntityWorldMut) + Send + 'static) {
    queue.push(write.with_entity(entity).handle_error_with(ignore));
}

/// The drawings a bind may take: each object's entity and its place as drawn ([`Drawings::places`]).
#[derive(SystemParam)]
pub(crate) struct Drawings<'w, 's> {
    creatures: Query<'w, 's, (Entity, &'static Draws, &'static Transform)>,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
}

impl Drawings<'_, '_> {
    /// Each object's entity with its place, by the object's id: the drawing its id finds, where it is
    /// placed. Read before a bind, which runs over the whole world (core's, which holds the app's): the bind reads the
    /// places as they stood when it began, its own writes to the app queued to after it.
    pub(crate) fn places(&self) -> HashMap<u32, (Entity, Transform)> {
        self.creatures
            .iter()
            .filter_map(|(entity, draws, at)| {
                let id = self.ids.get(draws.0).ok()?.0;
                (self.objects.entity(id) == Some(entity)).then_some((id, (entity, *at)))
            })
            .collect()
    }
}
