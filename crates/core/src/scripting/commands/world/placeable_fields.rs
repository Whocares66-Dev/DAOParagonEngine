//! The placeable script commands' handlers (a placeable's and a trap's fields and texts, its action result and base type), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    GET_PLACEABLE_ACTION, GET_PLACEABLE_STATE, SET_PLACEABLE_STATE, SET_TRAP_DETECTED,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::tables::placeable_types;
use crate::world::World;
use crate::world::objects::placeable::Placeable;
use crate::world::objects::script_commands;
use crate::world::objects::script_commands::{FIELDS, TEXTS};
use crate::world::objects::script_commands::{NOT_PLACEABLE, OBJECT_ONLY, PLACEABLE_ONLY};
use crate::world::state::object::ObjectType;
use std::sync::Arc;

impl Functions<'_> {
    /// The handler of the getters `FIELDS` lists, and of GetPlaceableState (0x0065F590, +0x658) and GetPlaceableAction
    /// (0x0065EF60, +0x68C), which read the placeable's own words.
    pub(crate) fn get_placeable_state(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let word: Option<fn(&Placeable) -> i32> = match command {
            GET_PLACEABLE_STATE => Some(Placeable::state),
            GET_PLACEABLE_ACTION => Some(Placeable::action_in_use),
            _ => None,
        };
        let field = FIELDS.iter().find(|f| f.0 == command);
        if word.is_none() && field.is_none() {
            return Err(format!("script function {command} is not one of FIELDS' getters"));
        }
        let refused = |w: &World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        // The trap getters are `ScriptCommand::GetObjectProperty`'s (0x00668A20), which pops by the count for all its commands.
        let o = if crate::scripting::commands::OBJECT_PROPERTY_GETTERS.contains(&command) {
            Self::pop_object_property(m, args)?.0
        } else {
            m.pop_object()?
        };
        // HasConversation (0x0065DB60 over `ForScript_HasConversation` 0x00A29F60: the resref's first byte, +0x21, non-zero;
        // DAOLib dev/script_commands/dialog.md) and
        // GetNameStrref (0x00669370, objects.md) find the object with `GetObjectById`: an
        // object not there, an area, the module or the party answers 0 (the name's strref
        // too, not -1).
        let unread = OBJECT_ONLY.contains(&command) && self.game.world.object(o).is_none();
        let v = if unread {
            0
        } else if refused(self.game.world, o) {
            if command == GET_PLACEABLE_STATE {
                NOT_PLACEABLE
            } else {
                0
            }
        } else if let Some(word) = word {
            self.game
                .world
                .get(o)
                .and_then(|p| p.placeable.as_ref())
                .map_or(0, word)
        } else {
            field.map_or(0, |&(_, _, key, default)| self.state_of(o, key, default))
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// The handler of the setters `FIELDS` lists, and of SetPlaceableState (0x0065EE60) and SetTrapDetected (0x0065A740),
    /// which go to the placeable's state machine.
    pub(crate) fn set_placeable_state_command(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let key = FIELDS.iter().find(|f| f.1 == command).map(|f| f.2);
        if key.is_none() && !matches!(command, SET_PLACEABLE_STATE | SET_TRAP_DETECTED) {
            return Err(format!("script function {command} is not one of FIELDS' setters"));
        }
        let refused = |w: &World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        if refused(self.game.world, o) {
            return Ok(());
        }
        match (command, key) {
            (SET_PLACEABLE_STATE, _) => self.set_placeable_state(o, v),
            (SET_TRAP_DETECTED, _) => self.set_trap_detected(o, v),
            (_, Some(crate::world::objects::script_commands::HEALTH_PATH)) => {
                script_commands::set_health(&mut self.game, o, v)
            }
            (_, Some(key)) => {
                if let Some(o) = self.game.world.get_mut(o) {
                    o.set_word(key, v);
                }
            }
            (_, None) => {}
        }
        Ok(())
    }

    /// The handler of the getters `TEXTS` lists.
    pub(crate) fn get_placeable_popup_text(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let Some(&(_, key)) = TEXTS.iter().find(|t| t.0 == command) else {
            return Err(format!("script function {command} is not one of TEXTS' getters"));
        };
        let refused = |w: &World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        let o = m.pop_object()?;
        // `GetPlaceableById` (0x005D5B40, the `JZ` at 0x0065F35D): anything not a placeable gives the empty string, both
        // reads below behind it.
        let s = self
            .game
            .world
            .get(o)
            .filter(|_| !refused(self.game.world, o))
            .and_then(|p| match p.field(key)? {
                crate::world::state::record::Value::Text(text) => Some(text),
                // GetPlaceablePopupText (0x0065F2E0): the placeable's LocPopupText (+0x5B8), its text, else its talk-table
                // string taken when it is asked (`LocString::GetText` 0x004D1EB0 resolving through 0x004D1D50); a string
                // the table lacks, or no table, is empty.
                crate::world::state::record::Value::Tlk(t) => t.text.or_else(|| self.game.tables().string(t.strref?)),
                _ => None,
            });
        m.push(Value::String(Arc::from(s.unwrap_or_default())));
        Ok(())
    }

    // Placeables.
    // SetPlaceableActionResult 0x0065EEC0: handler (DAOLib dev/script_commands)
    pub(crate) fn set_placeable_action_result(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let refused = |w: &World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        // SETPLACEABLEACTIONRESULT (0x0065EEC0) over `ForScript_SetPlaceableActionResult` (0x0074FC10).
        let o = m.pop_object()?;
        let action = m.pop_int()?;
        let success = m.pop_int()? != 0;
        let variation = m.pop_int()? != 0;
        // The object, the action, success and variation all popped first (0x0065EECD..0x0065EF14), then found by
        // `GetPlaceableById` (0x005D5B40, called at 0x0065EF27): anything not a placeable is left alone, its action
        // under way too (the `JZ` at 0x0065EF2E past the call).
        if refused(self.game.world, o) {
            return Ok(());
        }
        self.placeable_action_result(o, action, success, variation);
        Ok(())
    }

    pub(crate) fn get_placeable_base_type(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let refused = |w: &World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        // GetPlaceableBaseType (0x0065EFC0, placeables.md): the placeable's byte +0x638, placeable_types' BaseType at its
        // Appearance's row as `CCPlaceable::ReadFields` 0x00750370 reads it at its template's load (so its low 8 bits;
        // [`placeable_types::base_type`] where the host gave the record none), and 0 for anything not a placeable.
        let o = m.pop_object()?;
        let v = match self.game.world.get(o).filter(|_| !refused(self.game.world, o)) {
            None => 0,
            Some(p) => p
                .placeable
                .as_ref()
                .and_then(|h| h.base_type)
                .unwrap_or_else(|| placeable_types::base_type(self.game.tables(), p.appearance) & 0xFF),
        };
        m.push(Value::Int(v));
        Ok(())
    }
}
