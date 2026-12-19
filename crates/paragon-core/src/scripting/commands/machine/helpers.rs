//! Shared argument-popping, value-building, and world-lookup helpers for script command handlers.

use crate::game::combat;
use crate::game::commands::queue::Orders;
use crate::game::party::membership;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{INTS, OBJECT_INVALID, OBJECTS, Value};
use crate::world::state::object::ObjectType;
use crate::world::state::object::place::Place;
use crate::world::state::script_variables::Locals;
use std::sync::Arc;

/// Pops an optional integer when `args >= min_args`, otherwise returns `default`.
pub(in crate::scripting::commands) fn opt_int(
    m: &mut Machine,
    args: u8,
    min_args: u8,
    default: i32,
) -> Result<i32, String> {
    if args >= min_args { m.pop_int() } else { Ok(default) }
}

/// Pops an optional boolean integer (`!= 0`) when `args >= min_args`, otherwise returns `default`.
pub(in crate::scripting::commands) fn opt_bool(
    m: &mut Machine,
    args: u8,
    min_args: u8,
    default: bool,
) -> Result<bool, String> {
    Ok(if args >= min_args { m.pop_int()? != 0 } else { default })
}

/// Pops an optional float when `args >= min_args`, otherwise returns `default`.
pub(in crate::scripting::commands) fn opt_float(
    m: &mut Machine,
    args: u8,
    min_args: u8,
    default: f32,
) -> Result<f32, String> {
    if args >= min_args { m.pop_float() } else { Ok(default) }
}

/// Pops an optional string when `args >= min_args`, otherwise returns `""`.
pub(in crate::scripting::commands) fn opt_string(m: &mut Machine, args: u8, min_args: u8) -> Result<Arc<str>, String> {
    if args >= min_args {
        m.pop_string()
    } else {
        Ok(Arc::from(""))
    }
}

/// Pops an optional object when `args >= min_args`, otherwise returns `OBJECT_INVALID`.
pub(in crate::scripting::commands) fn opt_object(m: &mut Machine, args: u8, min_args: u8) -> Result<u32, String> {
    if args >= min_args {
        m.pop_object()
    } else {
        Ok(OBJECT_INVALID)
    }
}

/// Builds an object array `Value` from object IDs.
pub(in crate::scripting::commands) fn objects_array(ids: impl IntoIterator<Item = u32>) -> Value {
    Value::array(OBJECTS, ids.into_iter().map(Value::Object).collect())
}

/// Builds an int array `Value` from integer values.
pub(in crate::scripting::commands) fn ints_array(ids: impl IntoIterator<Item = i32>) -> Value {
    Value::array(INTS, ids.into_iter().map(Value::Int).collect())
}

impl Functions<'_> {
    /// Whether the world currently has a party (`GetParty`).
    pub(in crate::scripting::commands) fn has_party(&self) -> bool {
        membership::get_party(self.game.world).is_some()
    }

    /// Whether the world currently has a live module object.
    pub(in crate::scripting::commands) fn has_module(&self) -> bool {
        self.game.world.get(self.game.world.module()).is_some()
    }

    /// Whether `o` is a live creature (`GetCreatureById`).
    pub(in crate::scripting::commands) fn is_creature(&self, o: u32) -> bool {
        combat::is_creature(self.game.world, o)
    }

    /// Whether `o` is a live area (`GetAreaById`).
    pub(in crate::scripting::commands) fn is_area(&self, o: u32) -> bool {
        self.game.world.get(o).is_some_and(|o| o.kind == ObjectType::Area)
    }

    /// Spatial placement of a live `CCObject` (`World::object` and `World::place`).
    pub(in crate::scripting::commands) fn placed_object(&self, o: u32) -> Option<&Place> {
        self.game.world.object(o).and(self.game.world.place(o))
    }

    /// Command queue of a live `CCObject` (`World::object` and `World::orders`).
    pub(in crate::scripting::commands) fn object_orders(&self, o: u32) -> Option<&Orders> {
        self.game.world.object(o).and(self.game.world.orders(o))
    }

    /// Pops `(object, name)`, reads `object`'s local variable table if it has one, and pushes the result (or
    /// `missing()` when the object does not exist or has no variable table).
    pub(in crate::scripting::commands) fn get_local_with(
        &self,
        m: &mut Machine,
        missing: impl FnOnce() -> Value,
        read: impl FnOnce(&Locals, &str) -> Value,
    ) -> Result<(), String> {
        let object = m.pop_object()?;
        let name = m.pop_string()?;
        let value = match self.game.world.kept_script_state(object) {
            Some(o) => read(&o.locals, &name),
            None => missing(),
        };
        m.push(value);
        Ok(())
    }

    /// Pops `(object, name, value)` in order and writes `value` into `object`'s existing local variable if it has a
    /// script variable table.
    pub(in crate::scripting::commands) fn set_local_with<T>(
        &mut self,
        m: &mut Machine,
        pop: impl FnOnce(&mut Machine) -> Result<T, String>,
        write: impl FnOnce(&mut Locals, &str, T),
    ) -> Result<(), String> {
        let object = m.pop_object()?;
        let name = m.pop_string()?;
        let value = pop(m)?;
        if let Some(o) = self.game.world.kept_script_state_mut(object) {
            write(&mut o.locals, &name, value);
        }
        Ok(())
    }

    /// Pops an event handle and a script name (resource or string), resolves empty names to `OBJECT_SELF`'s own script,
    /// and dispatches the event via [`Self::hand_on`]. A null event handle returns without running scripts or
    /// listeners (`CCObject::DeliverEventScript` 0x006985F0 returns at `if (!ev)`).
    pub(in crate::scripting::commands) fn dispatch_handle_event(
        &mut self,
        m: &mut Machine,
        resource: bool,
        label: &str,
    ) -> Result<(), String> {
        let e = Self::pop_event_or_null(m)?;
        let raw = if resource {
            m.stack_pop_resource()?
        } else {
            m.pop_string()?
        };
        let Some(e) = e else {
            return Ok(());
        };
        let stem = if resource {
            raw.split_once('.').map_or(&*raw, |(stem, _)| stem)
        } else {
            &*raw
        };
        let own_script;
        let name = if stem.is_empty() {
            own_script = self
                .game
                .world
                .script_state(m.caller)
                .map_or_default(|o| o.script.clone());
            &own_script
        } else {
            stem
        };
        if let Err(error) = self.hand_on(m.caller, e, name) {
            self.game.note(format!("{label} {name}: {error}"));
        }
        Ok(())
    }
}
