use bevy::ecs::lifecycle::HookContext;
use bevy::ecs::system::SystemParam;
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;

use super::ClipSet;
use crate::scripting::objects::{Drawings, Draws};

impl ClipSet {
    /// The hook of a set put on a drawing (`on_insert`): the drawing's body has its rows on the object it draws
    /// ([`rows_holder`]). The rows the set was made with, carried in beside it on the drawing (a body made and its
    /// first play recorded), are moved to the object over any it had; a set brought with none gives the object a body's
    /// first rows (`AnimBase::AnimBase` 0x00A60B50) where it has none. A drawing that draws no object yet keeps them on
    /// itself until it does ([`put_rows`]).
    pub(super) fn bodied(mut world: DeferredWorld, context: HookContext) {
        let drawing = context.entity;
        let Some(object) = world.get::<Draws>(drawing).map(|d| d.0) else {
            world
                .commands()
                .entity(drawing)
                .try_insert_if_new(PlayingRows::default());
            return;
        };
        let carried = world.get::<PlayingRows>(drawing).cloned();
        let mut commands = world.commands();
        match carried {
            Some(rows) => {
                commands.entity(drawing).try_remove::<PlayingRows>();
                commands.entity(object).try_insert(rows);
            }
            None => {
                commands.entity(object).try_insert_if_new(PlayingRows::default());
            }
        }
    }

    /// The hook of a set taken off its drawing (`on_remove`, a despawn too): the body is gone, and its rows with it;
    /// the object has none until a body draws it again. Another drawing of the object with a set of its own (one made
    /// before the drawing it replaces is let go) keeps them.
    pub(super) fn unbodied(mut world: DeferredWorld, context: HookContext) {
        let drawing = context.entity;
        let holder = rows_holder(drawing, world.get::<Draws>(drawing));
        let drawn_on = holder != drawing
            && world
                .get::<Drawings>(holder)
                .is_some_and(|drawings| drawings.iter().any(|d| d != drawing && world.get::<Self>(d).is_some()));
        if !drawn_on {
            world.commands().entity(holder).try_remove::<PlayingRows>();
        }
    }
}

/// The entity a body's rows ([`PlayingRows`]) are on: the object its drawing draws ([`Draws`]), else the drawing itself
/// (a figure that draws no object, as the paperdoll's, or a drawing whose object is not yet in it).
pub fn rows_holder(drawing: Entity, draws: Option<&Draws>) -> Entity {
    draws.map_or(drawing, |d| d.0)
}

/// The bodies' rows read, each found from its drawing ([`rows_holder`]).
#[derive(SystemParam)]
pub struct Rows<'w, 's> {
    draws: Query<'w, 's, &'static Draws>,
    rows: Query<'w, 's, &'static PlayingRows>,
}

impl Rows<'_, '_> {
    /// The rows of the body drawn by `drawing`, none where it has none.
    pub fn of(&self, drawing: Entity) -> Option<&PlayingRows> {
        self.rows.get(rows_holder(drawing, self.draws.get(drawing).ok())).ok()
    }
}

/// The bodies' rows, to record plays in, each found from its drawing ([`rows_holder`]).
#[derive(SystemParam)]
pub struct RowsMut<'w, 's> {
    draws: Query<'w, 's, &'static Draws>,
    rows: Query<'w, 's, &'static mut PlayingRows>,
}

impl RowsMut<'_, '_> {
    /// The rows of the body drawn by `drawing`, none where it has none.
    pub fn of(&self, drawing: Entity) -> Option<&PlayingRows> {
        self.rows.get(rows_holder(drawing, self.draws.get(drawing).ok())).ok()
    }

    /// [`of`](Self::of), to record a play in.
    pub fn of_mut(&mut self, drawing: Entity) -> Option<Mut<'_, PlayingRows>> {
        let holder = rows_holder(drawing, self.draws.get(drawing).ok());
        self.rows.get_mut(holder).ok()
    }
}

/// The rows of the body drawn by `drawing`, in an exclusive system.
pub fn rows_in(world: &World, drawing: Entity) -> Option<&PlayingRows> {
    world.get::<PlayingRows>(rows_holder(drawing, world.get::<Draws>(drawing)))
}

/// Applies `f` to the entity holding `drawing`'s [`PlayingRows`] (either `drawing` itself or its drawn object).
fn with_rows_holder<R>(drawing: &mut EntityWorldMut, f: impl FnOnce(&mut EntityWorldMut) -> R) -> Option<R> {
    let holder = rows_holder(drawing.id(), drawing.get::<Draws>());
    if holder == drawing.id() {
        Some(f(drawing))
    } else {
        drawing.world_scope(|world| world.get_entity_mut(holder).ok().map(|mut object| f(&mut object)))
    }
}

/// The rows of the body `drawing` plays, taken from where they are before it is made to draw another object
/// (`scripting::objects::draw`): none where it has no clip set. A body whose rows went with the object it drew
/// (despawned) has its first ones (`AnimBase::AnimBase` 0x00A60B50).
pub(crate) fn take_rows(drawing: &mut EntityWorldMut) -> Option<PlayingRows> {
    if !drawing.contains::<ClipSet>() {
        return None;
    }
    let taken = with_rows_holder(drawing, |holder| holder.take::<PlayingRows>()).flatten();
    Some(taken.unwrap_or_default())
}

/// The rows [`take_rows`] took put where they are now that `drawing` draws another object (or none).
pub(crate) fn put_rows(drawing: &mut EntityWorldMut, rows: PlayingRows) {
    with_rows_holder(drawing, |holder| {
        holder.insert(rows);
    });
}
