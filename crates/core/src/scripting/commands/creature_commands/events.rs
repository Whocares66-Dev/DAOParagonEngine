//! The script commands' handlers of an event's script, location and listeners (HandleEvent_String, SetEventScript,
//! RegisterEventListener), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::script_commands;
use crate::game::commands::script_commands::{LISTENABLE_TYPES_END, resource_name};
use crate::game::commands::{Location, put};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{GET_EVENT_LOCATION, SET_EVENT_LOCATION, UNREGISTER_EVENT_LISTENER};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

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
        let e = Self::pop_event(m)?;
        let name = m.pop_string()?;
        let caller = m.caller;
        let name = if name.is_empty() {
            self.game
                .world
                .script_state(caller)
                .map(|o| o.script.clone())
                .unwrap_or_default()
        } else {
            name.to_string()
        };
        // As HANDLEEVENT, no answer is read from the run (the CALLs at 0x006589D3, 0x00658A11 and 0x00658A4B
        // return nothing; `XOR EAX,EAX` at 0x00658A77): a handed script that fails ends alone.
        if let Err(error) = self.hand_on(caller, e, &name) {
            self.game.note(format!("HandleEvent_String {name}: {error}"));
        }
        Ok(())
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
        let e = Self::pop_event(m)?;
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
            let area = self
                .game
                .world
                .object(e.creator)
                .and(self.game.world.place(e.creator))
                .map_or(0, |o| o.area);
            let position = e.data.vectors().get(i).copied().unwrap_or(Vec3::ZERO);
            let v = script_commands::location_value(Location {
                area,
                position,
                ..Location::empty()
            });
            m.push(v);
        } else {
            // GetEventResource (0x00659090, the event's `CScriptEvent::GetResource` 0x0069C0F0): a name that is not a
            // resource's name (1 to 32
            // characters of letters, digits, `_-() .`, with an extension of up to 3 after
            // a `.` not first) reads back empty.
            let r = e.resources.get(i).filter(|r| resource_name(r)).cloned();
            m.push(Value::Resource(r.unwrap_or_default().into()));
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
        let mut e = Self::pop_event(m)?;
        let index = m.pop_int()?;
        let i = usize::try_from(index).ok();
        if command == SET_EVENT_LOCATION {
            let l = script_commands::pop_location(m)?;
            if let Some(i) = i {
                e.data.set_vector(i, l.position);
            }
        } else {
            let r = m.stack_pop_resource()?.to_string(); // StackPopResource, 0x0065925F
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
        let v = Self::event_value(e);
        m.push(v);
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
        let stem = script.split('.').next().unwrap_or_default().to_owned();
        if let Some(o) = self.game.world.kept_script_state_mut(object) {
            o.script = stem;
        }
        Ok(())
    }
}
