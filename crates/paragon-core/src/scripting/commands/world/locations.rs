//! The location script commands' handlers (a location's position, facing, orientation and area, IsLocationSafe,
//! GetSafeLocation), each a slot of the exe's `CVirtualMachineCommands` table.

use std::sync::Arc;

use crate::game::commands::script_commands::{location_value, pop_location};
use crate::game::commands::{LOCATION, Location};
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{SET_LOCATION_AREA, SET_LOCATION_FACING, SET_LOCATION_POSITION};
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, Value};
use crate::world::objects::script_commands::{set_location_facing, set_location_orientation};
use crate::world::state::engine_structures::EngineData;

mod safety;

#[cfg(test)]
pub(crate) mod tests;

#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
impl Functions<'_> {
    pub(crate) fn get_orientation_from_location(&self, m: &mut Machine) -> Result<(), String> {
        // GetOrientationFromLocation (0x0065B7B0, locations.md): the orientation vector, raw; a default location's
        // is (0, 0, 0), a normalized one's keeps its z. A null location handle is not ported: the exe reads +0x10 of
        // the null pointer the pop copies (0x0065B7F6) and faults; `pop_location` answers the default location's.
        let l = pop_location(m)?;
        m.push_vector(l.vector());
        Ok(())
    }

    /// The handler of `SET_LOCATION_POSITION | SET_LOCATION_FACING | SET_LOCATION_AREA | SET_LOCATION_ORIENTATION`.
    pub(crate) fn set_location_part(&self, m: &mut Machine, command: u16) -> Result<(), String> {
        update_location(m, |m, mut location| {
            match command {
                SET_LOCATION_POSITION => location.position = m.pop_vector()?,
                SET_LOCATION_FACING => location = set_location_facing(location, m.pop_float()?),
                SET_LOCATION_AREA => location.area = m.pop_object()?,
                _ => location = set_location_orientation(location, m.pop_vector()?),
            }
            Ok(Some(location))
        })
    }
}

/// Pops the location before other arguments. Reuses its cell for a no-op or an exclusively owned update.
fn update_location(
    m: &mut Machine,
    update: impl FnOnce(&mut Machine, Location) -> Result<Option<Location>, String>,
) -> Result<(), String> {
    let mut engine = match m.pop()? {
        Value::Engine(engine @ Engine { kind: LOCATION, .. }) => engine,
        v => return Err(format!("a location wanted, {v:?} found")),
    };
    let previous = match engine.data() {
        Some(EngineData::Location(location)) => Some(*location),
        _ => None,
    };
    let value = match update(m, previous.unwrap_or_else(Location::empty))? {
        None if previous.is_some() => Value::Engine(engine),
        None => location_value(Location::empty()),
        Some(location) => {
            if let Some(EngineData::Location(held)) = engine.data.as_mut().and_then(Arc::get_mut) {
                *held = location;
                Value::Engine(engine)
            } else {
                location_value(location)
            }
        }
    };
    m.push(value);
    Ok(())
}
