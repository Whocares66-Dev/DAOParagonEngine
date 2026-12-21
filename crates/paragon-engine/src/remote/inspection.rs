//! The remote control's inspection: the creatures, an object in full, the snapshot, the log, the script trace.

mod area;
mod creatures;
mod journal;
pub(super) use area::{area_objects, locked};
pub(super) use journal::journal;
mod diagnostics;
mod mods;
mod object;
mod object_state;
mod snapshot;

use bevy::ecs::component::Mutable;
use bevy::prelude::*;
use paragon_core::world::state::object_table::Objects;

pub(super) use creatures::creatures;
pub(super) use diagnostics::{log_lines, trace, watchdog};
pub(super) use mods::{mod_tool, mod_tools, mods};
pub(super) use object::object;
// The creation's answer (gui_input.rs's `chargen`).
#[cfg(feature = "gui")]
pub(super) use object::object_json;
pub(super) use snapshot::{mode_name, snapshot};

/// An object's component, addressed by the id used in remote commands.
pub(super) fn object_component<T: Component>(world: &World, id: u32) -> Option<&T> {
    world.get(world.resource::<Objects>().entity(id)?)
}

pub(super) fn object_component_mut<T: Component<Mutability = Mutable>>(
    world: &mut World,
    id: u32,
) -> Option<Mut<'_, T>> {
    let entity = world.resource::<Objects>().entity(id)?;
    world.get_mut(entity)
}

#[cfg(test)]
mod tests;
