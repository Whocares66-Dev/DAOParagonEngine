//! The placeable script commands' handlers (a placeable's and a trap's fields and texts, its action result and base type), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::GET_PLACEABLE_STATE;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::objects::script_commands::{FIELDS, TEXTS};
use crate::world::objects::script_commands::{NOT_PLACEABLE, OBJECT_ONLY, PLACEABLE_ONLY};
use crate::world::objects::{PLACEABLE_ACTION, PLACEABLE_STATE};
use crate::world::state::object::ObjectType;
use std::sync::Arc;

impl Functions<'_> {
    /// The handler of the getters `FIELDS` lists.
    pub(crate) fn get_placeable_state(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let Some(&(_, _, key, default)) = FIELDS.iter().find(|f| f.0 == command) else {
            return Err(format!("script function {command} is not one of FIELDS' getters"));
        };
        let refused = |w: &crate::world::World, o: u32| {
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
        let unread = OBJECT_ONLY.contains(&command) && self.world.object(o).is_none();
        let v = if unread {
            0
        } else if refused(self.world, o) {
            if command == GET_PLACEABLE_STATE {
                NOT_PLACEABLE
            } else {
                0
            }
        } else {
            self.state_of(o, key, default)
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// The handler of the setters `FIELDS` lists.
    pub(crate) fn set_placeable_state_command(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let Some(&(_, _, key, _)) = FIELDS.iter().find(|f| f.1 == command) else {
            return Err(format!("script function {command} is not one of FIELDS' setters"));
        };
        let refused = |w: &crate::world::World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        if refused(self.world, o) {
            return Ok(());
        }
        if key == PLACEABLE_STATE {
            self.set_placeable_state(o, v);
        } else if key == "health" {
            self.set_health(o, v);
        } else if let Some(o) = self.world.get_mut(o) {
            o.state.insert(key, v);
        }
        Ok(())
    }

    /// The handler of the getters `TEXTS` lists.
    pub(crate) fn get_placeable_popup_text(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let Some(&(_, key)) = TEXTS.iter().find(|t| t.0 == command) else {
            return Err(format!("script function {command} is not one of TEXTS' getters"));
        };
        let refused = |w: &crate::world::World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        let o = m.pop_object()?;
        // `GetPlaceableById` (0x005D5B40, the `JZ` at 0x0065F35D): anything not a placeable gives the empty string, both
        // reads below behind it.
        let s = self.world.get(o).filter(|_| !refused(self.world, o)).and_then(|p| {
            p.strings.get(key).cloned().or_else(|| {
                // GetPlaceablePopupText (0x0065F2E0): the placeable's LocPopupText (+0x5B8), its talk-table string
                // taken when it is asked (`LocString::GetText` 0x004D1EB0 resolving through 0x004D1D50); a string
                // the table lacks, or no table, is empty.
                let id = p.state.get("popup_strref").copied().filter(|_| key == "popup_text")?;
                self.data?.string(id)
            })
        });
        m.push(Value::String(Arc::from(s.unwrap_or_default())));
        Ok(())
    }

    // Placeables.
    // SetPlaceableActionResult 0x0065EEC0: handler (DAOLib dev/script_commands)
    pub(crate) fn set_placeable_action_result(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let refused = |w: &crate::world::World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        // SetPlaceableActionResult (0x0074FC10, lib-agent-2's reading; the row's lookup is
        // `PlaceableStateTable::GetActionResult` 0x00A3BB10: Action0 then Action1, SuccessN or SuccessNa): on success, the
        // state its controller's row gives the action (SuccessN, or SuccessNa with the
        // variation) set as SetPlaceableState does; -1 changes nothing. The action under
        // way (GetPlaceableAction) is cleared either way.
        let o = m.pop_object()?;
        let action = m.pop_int()?;
        let success = m.pop_int()? != 0;
        let variation = m.pop_int()? != 0;
        // The object, the action, success and variation all popped first (0x0065EECD..0x0065EF14), then found by
        // `GetPlaceableById` (0x005D5B40, called at 0x0065EF27): anything not a placeable is left alone, its action
        // under way too (the `JZ` at 0x0065EF2E past the call).
        if refused(self.world, o) {
            return Ok(());
        }
        let row = self.placeable_row(o, None);
        if let Some(p) = self.world.get_mut(o) {
            p.state.remove(PLACEABLE_ACTION);
        }
        let to = row.and_then(|r| crate::world::objects::placeables::get_action_result(r, action, variation)); // CALL 0x00a3bb10 at 0x0074FC38
        if let Some(to) = to.filter(|_| success) {
            self.set_placeable_state(o, to);
        }
        Ok(())
    }

    pub(crate) fn get_placeable_base_type(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let refused = |w: &crate::world::World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        // GetPlaceableBaseType (0x0065EFC0, placeables.md): placeable_types' (93) BaseType
        // at its Appearance's row, read at its template's load into a byte (so its low 8
        // bits); 0 where the row or the tables are missing (the constructor's default, not
        // read), and for anything not a placeable. "base_type" where the host gives one.
        let o = m.pop_object()?;
        let v = match self.world.get(o).filter(|_| !refused(self.world, o)) {
            None => 0,
            Some(p) => p.state.get("base_type").copied().unwrap_or_else(|| {
                self.data
                    .and_then(|d| d.m2da_int(93, "BaseType", p.appearance, ""))
                    .map_or(0, |t| t & 0xFF)
            }),
        };
        m.push(Value::Int(v));
        Ok(())
    }
}
