//! The local variable script commands' handlers (GetLocalInt to SetLocalObject, GetLocalEvent, SetLocalEvent), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::names::{
    GET_LOCAL_FLOAT, GET_LOCAL_INT, GET_LOCAL_STRING, SET_LOCAL_FLOAT, SET_LOCAL_INT, SET_LOCAL_OBJECT,
    SET_LOCAL_STRING,
};
use crate::scripting::commands::{EVENT, Functions, store, text};
use crate::scripting::events::EventData;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};

impl Functions<'_> {
    // GetLocalInt 0x00655FA0, GetLocalFloat 0x00656290, GetLocalString 0x00656590, GetLocalObject 0x006568D0: handler (DAOLib dev/script_commands)
    /// The handler of `GET_LOCAL_INT | GET_LOCAL_FLOAT | GET_LOCAL_STRING | GET_LOCAL_OBJECT`.
    pub(in crate::scripting::commands) fn get_local_int(
        &mut self,
        m: &mut Machine,
        command: u16,
    ) -> Result<(), String> {
        // ForScript_GetLocalInt (0x00702E90), Float (0x00702EC0), String (0x00702EF0), Object (0x00702FB0): the
        // type's own table, so one name can be an int and a float apart; the type's default on a miss, a
        // destroyed object's stored id returned as it is.
        let object = m.pop_object()?;
        let name = m.pop_string()?;
        // The table (GETLOCALINT 0x00655FA0, the other three alike): an area's (type byte 4, slot 8's +0x260,
        // 0x00656056), the module's (3, slot 0x1C's +0x394, 0x0065606B), else slot 0x18's +0x2E0, which the party,
        // a world map and a pin do not answer (0x00656085): no table, the type's default whatever was stored.
        let locals = self
            .game
            .world
            .get(object)
            .filter(|o| o.kind.has_script_state())
            .map(|o| &o.locals);
        m.push(match command {
            GET_LOCAL_INT => Value::Int(locals.and_then(|l| l.ints.get(&*name)).copied().unwrap_or(0)),
            GET_LOCAL_FLOAT => Value::Float(locals.and_then(|l| l.floats.get(&*name)).copied().unwrap_or(0.0)),
            GET_LOCAL_STRING => text(locals.and_then(|l| l.strings.get(&*name)).cloned().unwrap_or_default()),
            _ => Value::Object(
                locals
                    .and_then(|l| l.objects.get(&*name))
                    .copied()
                    .unwrap_or(OBJECT_INVALID),
            ),
        });
        Ok(())
    }

    // SetLocalInt 0x00656120, SetLocalFloat 0x00656420, SetLocalString 0x00656750, SetLocalObject 0x00656A50: handler (DAOLib dev/script_commands)
    /// The handler of `SET_LOCAL_INT | SET_LOCAL_FLOAT | SET_LOCAL_STRING | SET_LOCAL_OBJECT`.
    pub(in crate::scripting::commands) fn set_local_int(
        &mut self,
        m: &mut Machine,
        command: u16,
    ) -> Result<(), String> {
        // ForScript_SetLocalInt (0x00703DB0), Float (0x00703DF0), String (0x00703E30), Object (0x00703E70): the
        // handler asks for no creation (`create` 0), so a name the object's template did not declare under this
        // type, which makes FindOrCreateVariable answer null (the `JZ` at 0x00703E03 then writes nothing), is left alone (DAOLib dev/script_commands/vars.md). That holds where the host says its objects'
        // locals are declared first (`Data::locals_declared_first`); until then a set makes the name.
        let declared_first = self.game.tables().locals_declared_first();
        let object = m.pop_object()?;
        let name = m.pop_string()?.to_string();
        // The value's typed pop comes before the object is looked up (SETLOCALINT 0x00656120: StackPopInteger at
        // 0x006561C5, GetGameObjectById at 0x006561D9; the other three alike): a value of the wrong type fails
        // the script whatever the object.
        let value = match (command, m.pop()?) {
            (SET_LOCAL_INT, v @ Value::Int(_))
            | (SET_LOCAL_FLOAT, v @ Value::Float(_))
            | (SET_LOCAL_STRING, v @ Value::String(_))
            | (SET_LOCAL_OBJECT, v @ Value::Object(_)) => v,
            (_, v) => return Err(format!("SetLocal ({command}) given {v:?}")),
        };
        // The table as the getters find it (0x006561E7-0x0065621F): an area's, the module's, else slot 0x18's,
        // which the party, a world map and a pin do not answer (`JZ` at 0x00656214): nothing is written.
        if let Some(o) = self.game.world.get_mut(object).filter(|o| o.kind.has_script_state()) {
            let l = &mut o.locals;
            // The setters' flag argument is 1 (0x0065685C): the variable's changed byte is set, which every
            // write through `Vars` does.
            match value {
                Value::Int(v) => store(&mut l.ints, name, v, declared_first),
                Value::Float(v) => store(&mut l.floats, name, v, declared_first),
                Value::String(v) => store(&mut l.strings, name, v.to_string(), declared_first),
                Value::Object(v) => store(&mut l.objects, name, v, declared_first),
                _ => unreachable!("matched above"),
            }
        }
        Ok(())
    }

    // GetLocalEvent 0x006571F0: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_local_event(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetLocalEvent: the object popped (0x0065723E), then the name (0x00657269). The table as the other
        // getters find it: an area's (type byte 4, slot 8's +0x260, 0x006572B3), the module's (3, slot 0x1C's
        // +0x394, 0x006572C6), else slot 0x18's +0x2E0, which the party, a world map and a pin do not answer
        // (`JZ` at 0x006572D5). There ForScript_GetLocalEvent (0x007030C0) answers a copy of the stored event,
        // or a new default one (type 0) for a name not stored. With no object, or no table, the pointer stays
        // null (EDI zeroed at 0x0065723C) and StackPushEngineStructure(0, null) (0x0065731D) pushes the null
        // event, which GetEventInteger answers -1 for, not the default one.
        let object = m.pop_object()?;
        let name = m.pop_string()?;
        let Some(locals) = self
            .game
            .world
            .get(object)
            .filter(|o| o.kind.has_script_state())
            .map(|o| &o.locals)
        else {
            m.push(Value::Engine(Engine { kind: EVENT, id: 0 }));
            return Ok(());
        };
        let e = locals.events.get(&*name).cloned().unwrap_or_else(|| EventData::new(0));
        let v = self.event_value(e);
        m.push(v);
        Ok(())
    }

    // SetLocalEvent 0x00657380: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn set_local_event(&mut self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        let name = m.pop_string()?.to_string();
        let e = self.pop_event(m)?;
        // ForScript_SetLocalEvent (0x00703F80): a declared name only, as the other setters (`create` 0, pushed at
        // 0x006574AD); a copy of the event stored. The table as GetLocalEvent finds it (0x00657446-0x00657489):
        // an area's, the module's, else slot 0x18's, which the party, a world map and a pin do not answer (`JZ`
        // at 0x00657476): nothing is written. The three pops come before the object is looked up (0x0065743B).
        // Left: the null event, which the handler hands ForScript_SetLocalEvent unchecked (0x006574A7) and
        // CScriptEvent_copy (0x0069CB10) reads through, a fault in the exe; here it stores the empty event. And
        // a set over an event already held: CScriptEvent::operator= (0x00702650) copies the popped event's array
        // pointers, not the arrays, and the handler then frees the popped event (0x006574CA), so the exe's
        // stored event is left on freed memory; here the stored event is the value given.
        let declared_first = self.game.tables().locals_declared_first();
        if let Some(o) = self.game.world.get_mut(object).filter(|o| o.kind.has_script_state()) {
            store(&mut o.locals.events, name, e, declared_first);
        }
        Ok(())
    }
}
