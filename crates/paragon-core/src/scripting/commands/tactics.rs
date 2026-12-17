//! The scripts' side of a party member's tactics: the fifteen script commands, each a slot of the exe's
//! `CVirtualMachineCommands` table, each looking the creature up for itself (`PartyTactics::Of` 0x007AD0D0) and its row
//! by the scripts' index, counted from 1 (`EntryOf` 0x007ADCF0).
//!
//! A creature with no tactics (anything outside the party's pool) answers every getter with its default and takes no
//! write. The AI scripts (`ai_main_h_2`) read the rows with these getters. During combat decisions the script's
//! rounded ability cost also has to pass the cast command's resource check.

use crate::ai::tactics::party_tactics::PartyTactics;
use crate::ai::tactics::row::TacticRow;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;

/// Pops a creature and a row index and pushes what `read` gives of the row, `default` with no row.
fn push_row_value(
    world: &World,
    m: &mut Machine,
    default: Value,
    read: impl FnOnce(&TacticRow) -> Value,
) -> Result<(), String> {
    let creature = m.pop_object()?;
    let index = m.pop_int()?;
    let row = PartyTactics::of(world, creature).and_then(|t| t.row(index));
    m.push(row.map_or(default, read));
    Ok(())
}

impl Functions<'_> {
    /// `GetNumTactics` (0x0066D580): the row count, 0 while the party AI is off or with no tactics.
    pub(crate) fn get_num_tactics(&self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let count = PartyTactics::of(self.game.world, creature).map_or(0, PartyTactics::rows_for_scripts);
        m.push(Value::Int(count as i32));
        Ok(())
    }

    /// `SetNumTactics` (0x0066D600): the rows and every custom slot resized (`PartyTactics::SetNumTactics` 0x007AFB70).
    /// The third argument, popped only when the call has three, asks for the "new tactics slot" alert when the count
    /// grew (`Notifications::AddTacticsSlotAlert` 0x00629870); a level-up grants slots this way.
    ///
    /// A negative count changes nothing: taken unsigned it is past the vector's maximum size, so the resize throws
    /// before any row is made (0x007AF3A0) and the alert is not reached.
    pub(crate) fn set_num_tactics(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let creature = m.pop_object()?;
        let count = m.pop_int()?;
        let alert = (if args >= 3 { m.pop_int()? } else { 0 }) != 0;
        PartyTactics::resize_script_rows(self.game.world, creature, count, alert);
        Ok(())
    }

    /// `IsPartyAIEnabled` (0x0066AC60): the party AI switch, 0 with no tactics.
    pub(crate) fn is_party_ai_enabled(&self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let on = PartyTactics::of(self.game.world, creature).is_some_and(PartyTactics::party_ai);
        m.push(Value::Int(on.into()));
        Ok(())
    }

    /// `GetTacticPresetID` (0x00651650): the predefined preset the rows hold (`GetPresetId` 0x007ADAB0), 0 with none.
    pub(crate) fn get_tactic_preset_id(&self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        m.push(Value::Int(
            PartyTactics::of(self.game.world, creature).map_or(0, PartyTactics::preset_id),
        ));
        Ok(())
    }

    /// `AddTacticPresetID` (0x00651710): a predefined preset the creature may load (`AddPresetId` 0x007AF4E0).
    pub(crate) fn add_tactic_preset_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let id = m.pop_int()?;
        if let Some(t) = PartyTactics::of_mut(self.game.world, creature) {
            t.add_preset_id(id);
        }
        Ok(())
    }

    /// `SetTacticPresetID` (0x006516B0): a predefined preset loaded ([`PartyTactics::load_predefined`]).
    pub(crate) fn set_tactic_preset_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let id = m.pop_int()?;
        PartyTactics::load_predefined(&mut self.game, creature, id);
        Ok(())
    }

    /// `IsTacticEnabled` (0x0066ACC0) reads [`TacticRow::in_use`].
    ///
    /// Improvement over the exe: the exe answers the row alone, so the combat script, which rounds an ability's cost
    /// down, can pick a row the cast gate (`CanUseAbility` 0x0071CE90) refuses for its exact cost (32 stamina for a
    /// 32.456 talent), issue a command that completes at once and pick the same row again every frame. During the
    /// caller's own command completion an ability the gate would refuse for cost is answered as not enabled.
    pub(crate) fn is_tactic_enabled(&self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let index = m.pop_int()?;
        let world = &*self.game.world;
        let row = PartyTactics::of(world, creature).and_then(|t| t.row(index));
        let enabled = row.is_some_and(|r| {
            if !r.in_use() || r.command() != crate::ai::tactics::row::USE_ABILITY || creature != m.caller {
                return r.in_use();
            }
            let event = world.script_state(creature).and_then(|s| s.current_event_ref());
            if event.is_some_and(|e| e.kind == crate::game::commands::COMMAND_COMPLETE)
                && let (Some(stats), Some(c)) = (world.properties(creature), world.creature(creature))
            {
                return crate::game::abilities::gate::unpaid_cost(self.game.tables, stats, &c.modal, r.command_param())
                    .is_none();
            }
            true
        });
        m.push(Value::Int(enabled.into()));
        Ok(())
    }

    /// `GetTacticTargetType` (0x0066AD80).
    pub(crate) fn get_tactic_target_type(&self, m: &mut Machine) -> Result<(), String> {
        push_row_value(self.game.world, m, Value::Int(0), |r| Value::Int(r.target()))
    }

    /// `GetTacticCondition` (0x0066AEA0).
    pub(crate) fn get_tactic_condition(&self, m: &mut Machine) -> Result<(), String> {
        push_row_value(self.game.world, m, Value::Int(0), |r| Value::Int(r.condition()))
    }

    /// `GetTacticCommand` (0x0066AFC0).
    pub(crate) fn get_tactic_command(&self, m: &mut Machine) -> Result<(), String> {
        push_row_value(self.game.world, m, Value::Int(0), |r| Value::Int(r.command()))
    }

    /// `GetTacticCommandParam` (0x0066B050).
    pub(crate) fn get_tactic_command_param(&self, m: &mut Machine) -> Result<(), String> {
        push_row_value(self.game.world, m, Value::Int(0), |r| Value::Int(r.command_param()))
    }

    /// `GetTacticTargetObject` (0x0066AE10): the row's target follower word as an object
    /// ([`NamedFollower::word`](crate::ai::tactics::row::NamedFollower::word)), 0 with no row.
    pub(crate) fn get_tactic_target_object(&self, m: &mut Machine) -> Result<(), String> {
        push_row_value(self.game.world, m, Value::Object(0), |r| {
            Value::Object(r.target_follower().word())
        })
    }

    /// `GetTacticConditionObject` (0x0066AF30): the row's condition follower word as an object, OBJECT_INVALID with no
    /// row.
    pub(crate) fn get_tactic_condition_object(&self, m: &mut Machine) -> Result<(), String> {
        push_row_value(self.game.world, m, Value::Object(OBJECT_INVALID), |r| {
            Value::Object(r.condition_follower().word())
        })
    }

    /// `GetTacticCommandItemTag` (0x006614F0): the tag of the item a Use Item row uses, "" with no row.
    pub(crate) fn get_tactic_command_item_tag(&self, m: &mut Machine) -> Result<(), String> {
        push_row_value(self.game.world, m, Value::String("".into()), |r| {
            Value::String(r.item_tag().into())
        })
    }

    /// `SetTacticEntry` (0x006615F0): one row's on, target, condition, command and parameter, written only when the
    /// follower AI may use the condition, its base, the target and the command, and the command is valid for the row
    /// ([`Offers::command_valid`](crate::ai::tactics::offers::Offers::command_valid)); refused, nothing changes and nothing is said. Nothing is pushed.
    ///
    /// The exe hands the validity test the base condition's `FollowerAI` flag where the screen hands the base's row
    /// (0x00661799): 1 for a write that passes the flags, and table 139's row 1 has no AOE filter, so a script's write
    /// is never filtered by area. The item is "none" (0x0066179D), so the Use Item fall-back never runs.
    pub(crate) fn set_tactic_entry(&mut self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let index = m.pop_int()?;
        let written = TacticRow::from_script(
            m.pop_int()? != 0,
            m.pop_int()?,
            m.pop_int()?,
            m.pop_int()?,
            m.pop_int()?,
        );
        PartyTactics::write_script_row(self.game.world, self.game.tables, creature, index, &written);
        Ok(())
    }
}
