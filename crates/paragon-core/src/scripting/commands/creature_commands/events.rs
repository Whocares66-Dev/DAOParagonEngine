//! The script commands' handlers of an event's script, location and listeners (HandleEvent_String, SetEventScript,
//! RegisterEventListener), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::Location;
use crate::game::commands::script_commands::{self, LISTENABLE_TYPES_END};
use crate::game::data_arrays::put;
use crate::math::Vec3;
use crate::scripting::commands::event_delivery::{event_data, pop_event_handle};
use crate::scripting::commands::names::{GET_EVENT_LOCATION, SET_EVENT_LOCATION, UNREGISTER_EVENT_LISTENER};
use crate::scripting::commands::{EVENT, Functions};
use crate::scripting::events::EventData;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, Value};

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
impl Functions<'_> {
    // EnablevEvent 0x00658CC0: handler (DAOLib dev/script_commands)
    pub(crate) fn enablev_event(&mut self, m: &mut Machine) -> Result<(), String> {
        // EnablevEvent: the object's set (0x00698C00), the module's (`CCModule::SetEventEnabled` 0x00601610, tested by
        // `IsEventEnabled` 0x005FFE90) insert the type when bEnable is 0 and erase it otherwise; the area's
        // (0x00681750, its set at +0x3A8) is the same code. The object is `GetGameObjectById`'s (0x005D5840 at
        // 0x00658D15) and only three classes keep a set: a `CCObject` by its cast (slot +0x18, 0x00658D27), an area
        // (type byte 4, 0x00658D53) and the module (3, 0x00658D7A); the party, a world map or a pin changes nothing
        // (`ObjectType::has_script_state`).
        let object = m.pop_object()?;
        let enable = m.pop_int()? != 0;
        let kind = m.pop_int()?;
        if self.game.world.get(object).is_some_and(|o| o.kind.has_script_state()) {
            self.game.world.set_event_enabled(object, kind, enable);
        }
        Ok(())
    }

    /// The handler of `REGISTER_EVENT_LISTENER | UNREGISTER_EVENT_LISTENER`.
    pub(crate) fn register_event_listener(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // RegisterEventListener (0x00658DB0, DAOLib dev/script_commands/events.md; the area's 0x00682930 and the
        // module's 0x00601D00 find or make the record of the type in a list kept sorted by type, FindEventListener
        // 0x005FE8A0, and append the listener; the area's UnregisterEventListener 0x0067FAF0 removes it) ignores
        // EVENT_TYPE_LISTENER (21) and any type from 105 up (a signed compare: negative types are taken), so the
        // scripts' own events (1000 up) cannot be listened to; the listener is not looked up. UnregisterEventListener
        // (0x00658F20) has no such filter. Who hears what, and when: events::dispatch. The target is
        // `GetGameObjectById`'s (0x005D5840 at 0x00658E1A) and only three classes keep listeners: a `CCObject` by its
        // cast (slot +0x18, 0x00658E2C, 0x0069B270), an area (type byte 4, 0x00658E58) and the module (3, 0x00658E7F);
        // the party, a world map or a pin registers nothing (`ObjectType::has_script_state`).
        let target = m.pop_object()?;
        let listener = m.pop_object()?;
        let kind = m.pop_int()?;
        if command == UNREGISTER_EVENT_LISTENER {
            self.game.world.unlisten(target, listener, kind);
        } else if kind != crate::scripting::events::LISTENER
            && kind < LISTENABLE_TYPES_END
            && self.game.world.get(target).is_some_and(|o| o.kind.has_script_state())
        {
            self.game.world.listen(target, listener, kind);
        }
        Ok(())
    }

    pub(crate) fn handle_event_string(&mut self, m: &mut Machine) -> Result<(), String> {
        // HandleEvent_String (0x006588E0, events.md): the event handed to OBJECT_SELF at
        // once with sName as the script, or its own script where sName is empty; not
        // through engineevents.gda. By OBJECT_SELF's kind (Functions::hand_on): an area's or
        // the module's script run alone (0x0067BFB0, 0x005FE840); another object's through
        // Functions::deliver (0x006985F0), where an event type it has switched off or no
        // script runs nothing, and its listeners are told after. A script not in the install
        // runs nothing and the caller goes on (0x00658A77 returns 0; Functions::handle_event).
        // The exe does not cut ".ncs" from sName: nothing in the handler strips an extension, so
        // such a name loads as "x.ncs.ncs" (the loader 0x00A2DC10 appends ".ncs") and Resources::Find
        // (0x004D5BA0), lower-casing it and keying the type on its last three characters, finds the
        // type and no source: nothing runs, silently (events.md and FILES.md, read 2026-10-29 by
        // lib-agent-2). handle_event takes the name as given, so the same.
        // As HANDLEEVENT, no answer is read from the run (the CALLs at 0x006589D3, 0x00658A11 and 0x00658A4B
        // return nothing; `XOR EAX,EAX` at 0x00658A77): a handed script that fails ends alone.
        self.dispatch_handle_event(m, false, "HandleEvent_String")
    }

    // The running script: its name, and as a resource with its extension.
    // GetCurrentScriptName 0x00654D40: handler (DAOLib dev/script_commands)
    pub(crate) fn get_current_script_name(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::String(m.script.clone().into()));
        Ok(())
    }

    // GetCurrentScriptResource 0x00654D70: handler (DAOLib dev/script_commands)
    pub(crate) fn get_current_script_resource(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Resource(format!("{}.ncs", m.script).into()));
        Ok(())
    }

    // Events' locations and resources.
    /// The handler of `GET_EVENT_LOCATION | GET_EVENT_RESOURCE`.
    pub(crate) fn get_event_location(&self, m: &mut Machine, command: u16) -> Result<(), String> {
        let event = pop_event_handle(m)?;
        let empty = EventData::new(0);
        let e = event_data(&event).unwrap_or(&empty);
        // A negative index passes the exe's signed `count > index` test (JLE at 0x00658500) and reads outside the
        // vector; that read is undefined, so it answers the past-the-end (0, 0, 0) here.
        let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
        if command == GET_EVENT_LOCATION {
            // GetEventLocation (0x00658470, events.md): the event keeps a position alone
            // (its vector), (0, 0, 0) past the end; the area is its creator's where the
            // creator is now (its +0x254, 0x00658529), 0 (not OBJECT_INVALID, EDI cleared at 0x0065851E) for a
            // creator `GetObjectById` (0x005D5BE0 at 0x00658520, `World::object`) does not find: one not there, or
            // the module, an area or the party; the orientation (0, 0, 0, w) the empty one, which
            // GetFacingFromLocation reads back as -90 (0x00658577).
            let area = self.placed_object(e.creator).map_or(0, |o| o.area);
            let position = e.data.vectors().get(i).copied().unwrap_or(Vec3::ZERO);
            let v = script_commands::location_value(Location {
                area,
                position,
                ..Location::empty()
            });
            m.push(v);
        } else {
            // GetEventResource (0x00659090) validates CScriptEvent::GetResource (0x0069C0F0)
            // with the same resource name check as directory indexing (0x004C55F0).
            let name = e
                .resources
                .get(i)
                .filter(|r| paragon_formats::resources::is_valid_resource_name(r));
            m.push(Value::Resource(name.map_or("", String::as_str).into()));
        }
        Ok(())
    }

    /// The handler of `SET_EVENT_LOCATION | SET_EVENT_RESOURCE`.
    pub(crate) fn set_event_location(&self, m: &mut Machine, command: u16) -> Result<(), String> {
        // SetEventLocation (0x006585F0) keeps the location's position alone, its area and
        // orientation dropped; SetEventResource (0x006591D0, `ScriptBackend::ForScript_SetEventResource` 0x0069CF90)
        // the name as given, unchecked.
        // A negative index: SetEventLocation faults in the exe (CDataArrays::SetVector 0x00A5A9B0
        // resizes by index + 1 and stores at data + index x 16 with no bounds check, events.md, [C] by the
        // arithmetic); Paragon keeps "nothing changes".
        // The null event: both call into it with no test of the pointer (`event->SetVector` in 0x006585F0,
        // `backend->ForScript_SetEventResource` in 0x006591D0) and push it back. Here the arguments are popped and
        // the null handle is pushed back null, as SetEventInteger (0x006507C0) leaves it: it is not made an event of
        // type 0, which GetEventInteger would answer 0 for and SignalEvent would send.
        let mut event = Self::pop_event_or_null(m)?;
        let index = m.pop_int()?;
        let i = usize::try_from(index).ok();
        if command == SET_EVENT_LOCATION {
            let l = script_commands::pop_location(m)?;
            if let (Some(e), Some(i)) = (&mut event, i) {
                e.data.set_vector(i, l.position);
            }
        } else {
            let r = m.stack_pop_resource()?.to_string(); // StackPopResource, 0x0065925F
            if let Some(e) = &mut event {
                match i {
                    Some(i) => put(&mut e.resources, i, String::new(), r),
                    // -1 is past the count as unsigned (JC at 0x0069D01A), so the list is resized to index + 1,
                    // which wraps to 0 (`std::vector::resize` 0x0069CC70 at 0x0069D020): the list is cleared. The
                    // name then goes to what `ECDynArray::GetOrDefault` (0x0069BD60) answers out of range, the
                    // shared default string at 0xC35388, not to the event; that write into the shared default is
                    // not kept. Any other negative index asks the resize for some four billion names.
                    None if index == -1 => e.resources.clear(),
                    None => {}
                }
            }
        }
        m.push(event.map_or_else(|| Value::Engine(Engine::null(EVENT)), Self::event_value));
        Ok(())
    }

    pub(crate) fn set_event_script(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetEventScript (0x00658AA0, events.md): the name cut at its first `.`
        // (R"x.ncs" is x); empty clears the script, so its events then run nothing. Not
        // checked to exist; events already queued run the new one. The object is `GetGameObjectById`'s
        // (0x005D5840 at 0x00658B91) and the script is stored only where it has one: a `CCObject` by its cast
        // (slot +0x18, +0x26C at 0x00658BB9), an area or the module by its type byte (+0x14, 0x00658BD0 and
        // 0x00658BEA); the party, a world map or a pin keeps nothing (`ObjectType::has_script_state`).
        let object = m.pop_object()?;
        let script = m.stack_pop_resource()?; // StackPopResource, 0x00658B16
        if let Some(o) = self.game.world.kept_script_state_mut(object) {
            o.set_event_script(script.split('.').next().unwrap_or_default());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::scripting::commands::event_delivery::event_data;
    use crate::scripting::commands::names::{
        GET_EVENT_INTEGER, GET_EVENT_TYPE, SET_EVENT_LOCATION, SET_EVENT_RESOURCE, SIGNAL_EVENT,
    };
    use crate::scripting::commands::{EVENT, Functions};
    use crate::scripting::events::EventData;
    use crate::scripting::value::{Engine, Value};
    use crate::test_support::{call, location_cell, world};

    /// The two setters' value cells: a location and a resource's name.
    fn values() -> [(u16, Value); 2] {
        [
            (SET_EVENT_LOCATION, location_cell()),
            (SET_EVENT_RESOURCE, Value::Resource("abc".into())),
        ]
    }

    /// SetEventLocation (0x006585F0) and SetEventResource (0x006591D0) given the null event push it back null, as
    /// SetEventInteger (0x006507C0) does: GetEventInteger still answers -1 for it and SignalEvent sends nothing, at an
    /// index in range and at the -1 that clears a list alike.
    #[test]
    fn set_event_location_and_resource_keep_the_null_event_null() {
        let (mut w, _) = world();
        let hero = w.hero();
        let null = Value::Engine(Engine::null(EVENT));
        for (command, value) in values() {
            for index in [0, -1] {
                let out = call(&mut w, hero, command, &[null.clone(), Value::Int(index), value.clone()]);
                assert_eq!(
                    out,
                    std::slice::from_ref(&null),
                    "command {command} at {index} keeps null"
                );
                assert_eq!(
                    call(&mut w, hero, GET_EVENT_INTEGER, &[out[0].clone(), Value::Int(0)]),
                    [Value::Int(-1)],
                    "command {command} at {index}: no event of type 0 was made"
                );
                call(&mut w, hero, SIGNAL_EVENT, &[Value::Object(hero), out[0].clone()]);
                assert_eq!(w.queue_len(), 0, "command {command} at {index}: nothing to send");
            }
        }
    }

    /// An event that is one still takes the value and comes back an event of its type.
    #[test]
    fn set_event_location_and_resource_still_write_an_event() {
        const KIND: i32 = 1001;
        let (mut w, _) = world();
        let hero = w.hero();
        for (command, value) in values() {
            let event = Functions::event_value(EventData::new(KIND));
            let out = call(&mut w, hero, command, &[event, Value::Int(1), value]);
            let [Value::Engine(handle)] = out.as_slice() else {
                panic!("command {command}: {out:?}");
            };
            let data = event_data(handle).expect("an event");
            if command == SET_EVENT_LOCATION {
                assert_eq!(data.data.vectors().len(), 2, "grown to the index");
            } else {
                assert_eq!(data.resources, ["", "abc"]);
            }
            let kind = call(&mut w, hero, GET_EVENT_TYPE, &[out[0].clone()]);
            assert_eq!(kind, [Value::Int(KIND)]);
        }
    }
}
