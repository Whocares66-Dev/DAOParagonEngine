//! The tactics script commands' handlers, each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::combat::tactics::{LOAD_TACTICS_PRESET, Tactic};
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    GET_NUM_TACTICS, GET_TACTIC_COMMAND, GET_TACTIC_CONDITION, GET_TACTIC_CONDITION_OBJECT, GET_TACTIC_TARGET_OBJECT,
    GET_TACTIC_TARGET_TYPE, IS_TACTIC_ENABLED,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};

impl Functions<'_> {
    // Tactics: kept as scripts set them; the engine evaluates none (the scripts' ai_main_h_2
    // does: DAOLib dev/PARTY.md, "Does the engine evaluate tactics? No"). #34: only a
    // creature in the party's pool has them (`has_tactics`); the rest answer the defaults.
    /// The handler of `GET_NUM_TACTICS | GET_TACTIC_PRESET_ID`.
    pub(super) fn get_num_tactics(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // #34: GetNumTactics (0x0066D580) answers 0 while the party AI is off, or with no
        // tactics. GetTacticPresetID (0x00651650, `ForScript_GetTacticPresetID` 0x007ADAB0) answers the preset SetTacticPresetID made
        // the creature's (PresetType 2), else 0, and 0 while Dirty (the screen's change of a
        // row, `DirtyPreset`: a save may carry it).
        let o = m.pop_object()?;
        let v = self.creature_data(o).filter(|_| self.has_tactics(o)).map_or(0, |c| {
            if command == GET_NUM_TACTICS {
                c.num_tactics
            } else {
                c.tactic_preset()
            }
        });
        let off = command == GET_NUM_TACTICS && self.creature_data(o).is_some_and(|c| c.party_ai_off);
        m.push(Value::Int(if off { 0 } else { v }));
        Ok(())
    }

    pub(super) fn set_num_tactics(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetNumTactics (0x0066D600, Party.md; `PartyTactics::SetNumTactics` 0x007AFB70 through
        // `PartyTactics::ResizeEntries` 0x007AF2E0): a creature's tactics resized to n, those past it deleted, no clamp; bSendNotification's notice of new slots is the interface's.
        // A negative n changes nothing: taken unsigned it is at least the row count, so no row is deleted
        // (0x007AF31F), and it is past the vector's maximum size, so the resize (0x007AF3A0) throws before any
        // row is made, the live rows' first (0x007AFB86), and the handler's alert (0x0066D697) is not reached.
        let o = m.pop_object()?;
        let n = m.pop_int()?;
        let notify = (if args >= 3 { m.pop_int()? } else { 0 }) != 0;
        if let Some(c) = self.tactics_mut(o) {
            let gained = n.wrapping_sub(c.num_tactics);
            if n >= 0 {
                c.num_tactics = n;
                c.tactics.retain(|&i, _| i <= n);
                // Every custom preset is resized with it (Party.md).
                for custom in &mut c.tactic_custom {
                    custom.resize(n as usize, Tactic::default());
                }
            }
            // ScriptCommand::SETNUMTACTICS (0x0066D6B9): bSendNotification set and the count up by a positive
            // difference (the old count read before the resize): `Notifications::AddTacticsSlotAlert(creature,
            // difference)` (0x00629870) to the party.
            if notify && gained > 0 {
                self.world
                    .interface
                    .alert_requests
                    .push(crate::gui::AlertRequest::TacticsSlots { creature: o, gained });
            }
        }
        Ok(())
    }

    // AddTacticPresetID 0x00651710: handler (DAOLib dev/script_commands)
    pub(super) fn add_tactic_preset_id(&mut self, m: &mut Machine) -> Result<(), String> {
        // AddTacticPresetID (0x007AF4E0): any id, once, on a creature.
        let o = m.pop_object()?;
        let preset = m.pop_int()?;
        if let Some(c) = self.tactics_mut(o)
            && !c.tactic_presets.contains(&preset)
        {
            c.tactic_presets.push(preset);
        }
        Ok(())
    }

    // SetTacticPresetID 0x006516B0: handler (DAOLib dev/script_commands)
    pub(super) fn set_tactic_preset_id(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetTacticPresetID (0x007ADB40, Party.md): only a preset AddTacticPresetID added.
        // Every tactic is reset (enabled, the rest 0), EVENT_TYPE_LOAD_TACTICS_PRESET (83)
        // delivered at once to the creature (object 0 the creature, int 0 the preset) for
        // its scripts to fill them, and only then is the preset its own.
        let o = m.pop_object()?;
        let preset = m.pop_int()?;
        let Some(c) = self.tactics_mut(o).filter(|c| c.tactic_presets.contains(&preset)) else {
            return Ok(());
        };
        // 0x007ABEC0 on each row: the per-follower objects kept.
        for i in 1..=c.num_tactics {
            c.tactics.entry(i).or_default().reset();
        }
        let mut e = crate::scripting::events::EventData::new(LOAD_TACTICS_PRESET);
        // The creator alone (0x007ADC4E): the target stays OBJECT_INVALID, as the event's constructor leaves it, until
        // the delivery (`AIMaster::DeliverNow` 0x007ADC8F, `CCObject::EventHandler` type 10, then `DeliverEventScript`
        // 0x00698685) sets it to the creature: the script reads GetEventTarget() as the creature. The call at 0x006516FC.
        e.creator = o;
        e.objects = vec![o];
        e.ints = vec![preset];
        if let Err(error) = self.run_on_object(o, e) {
            self.log.push(format!("LOAD_TACTICS_PRESET of {o}: {error}"));
        }
        // PresetIndex, PresetType 2 (0x007ADCB4); the dirty flag (+0xE4) is not written here.
        if let Some(c) = self.creature_only_mut(o) {
            c.tactic_preset_index = c.tactic_presets.iter().position(|&p| p == preset).unwrap_or(0) as u8;
            c.tactic_preset_type = 2;
        }
        Ok(())
    }

    // GetTacticTargetType..GetTacticCommandParam: GetTacticCommandParam 0x0066B050 (entry +0xB8).
    /// The handler of `774..=GET_TACTIC_COMMAND_PARAM`.
    pub(super) fn is_tactic_enabled(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let o = m.pop_object()?;
        let index = m.pop_int()?;
        let t = self.tactic(o, index);
        m.push(Value::Int(match command {
            // #34: IsTacticEnabled (0x0066ACC0): on, and a target, a condition and a
            // command all set; the party AI switch not read.
            IS_TACTIC_ENABLED => (t.enabled && t.target_type != 0 && t.condition != 0 && t.command != 0).into(),
            // GetTacticTargetType 0x0066AD80: handler (DAOLib dev/script_commands)
            GET_TACTIC_TARGET_TYPE => t.target_type,
            // GetTacticCondition 0x0066AEA0: handler (DAOLib dev/script_commands)
            GET_TACTIC_CONDITION => t.condition,
            // GetTacticCommand 0x0066AFC0: handler (DAOLib dev/script_commands)
            GET_TACTIC_COMMAND => t.command,
            _ => t.param,
        }));
        Ok(())
    }

    // GetTacticTargetObject 0x0066AE10, GetTacticConditionObject 0x0066AF30: handler (DAOLib dev/script_commands)
    /// The handler of `GET_TACTIC_TARGET_OBJECT | GET_TACTIC_CONDITION_OBJECT`.
    pub(super) fn get_tactic_target_object(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // GetTacticTargetObject, GetTacticConditionObject (Party.md): the objects a
        // per-follower tactic names, which SetTacticEntry sets none of: a row none was given
        // answers its constructor's 0 (0x007AD310 makes TargetID and ConditionID 0). Out of
        // range, or not a creature, the target's handler answers object 0 too (`xor esi,esi`);
        // the condition's OBJECT_INVALID.
        let o = m.pop_object()?;
        let index = m.pop_int()?;
        let none = if command == GET_TACTIC_CONDITION_OBJECT && !self.has_tactic(o, index) {
            OBJECT_INVALID
        } else {
            0
        };
        let t = self.tactic(o, index);
        m.push(Value::Object(
            if command == GET_TACTIC_TARGET_OBJECT {
                t.target_object
            } else {
                t.condition_object
            }
            .unwrap_or(none),
        ));
        Ok(())
    }

    pub(super) fn get_tactic_command_item_tag(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetTacticCommandItemTag (0x006614F0): +0x128, the item's tag, which SetTacticEntry does not
        // set (a save's load and the item refresh, refresh_tactic_items, do).
        let o = m.pop_object()?;
        let index = m.pop_int()?;
        m.push(Value::String(self.tactic(o, index).item_tag.as_str().into()));
        Ok(())
    }

    pub(super) fn set_tactic_entry(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetTacticEntry (0x006615F0, Party.md): the index counted from 1, within the
        // creature's number of tactics; a tactic its tables or the validity test refuse
        // (tactic_allowed) is silently not set, and nothing is pushed either way. The preset is not marked changed. Only +0x58, +0x68, +0x88, +0xA8
        // and +0xB8 are written: the row's objects, its item and the item's strings stay.
        let o = m.pop_object()?;
        let index = m.pop_int()?;
        let t = Tactic {
            enabled: m.pop_int()? != 0,
            target_type: m.pop_int()?,
            condition: m.pop_int()?,
            command: m.pop_int()?,
            param: m.pop_int()?,
            ..Tactic::default()
        };
        if self.has_tactic(o, index)
            && self.tactic_allowed(o, &t)
            && let Some(c) = self.tactics_mut(o)
        {
            let e = c.tactics.entry(index).or_default();
            (e.enabled, e.target_type, e.condition, e.command, e.param) =
                (t.enabled, t.target_type, t.condition, t.command, t.param);
        }
        Ok(())
    }
}
