//! The scripts' side of a party member's tactics: the fifteen script commands, each a slot of the exe's
//! `CVirtualMachineCommands` table, each looking the creature up for itself (`PartyTactics::Of` 0x007AD0D0) and its row
//! by the scripts' index, counted from 1 (`EntryOf` 0x007ADCF0).
//!
//! A creature with no tactics (anything outside the party's pool) answers every getter with its default and takes no
//! write. The AI scripts (`ai_main_h_2`) read the rows with these getters and decide what a row means; the engine
//! decides nothing with them.

use super::offers::{Offers, TacticsTable};
use super::party_tactics::PartyTactics;
use super::row::TacticRow;
use crate::game::Game;
use crate::scripting::commands::Functions;
use crate::scripting::delivery::through_functions;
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

/// `GetNumTactics` (0x0066D580): the row count, 0 while the party AI is off or with no tactics.
fn get_num_tactics(world: &World, m: &mut Machine) -> Result<(), String> {
    let creature = m.pop_object()?;
    let count = PartyTactics::of(world, creature).map_or(0, PartyTactics::rows_for_scripts);
    m.push(Value::Int(count as i32));
    Ok(())
}

/// `SetNumTactics` (0x0066D600): the rows and every custom slot resized (`PartyTactics::SetNumTactics` 0x007AFB70).
/// The third argument, popped only when the call has three, asks for the "new tactics slot" alert when the count
/// grew (`Notifications::AddTacticsSlotAlert` 0x00629870); a level-up grants slots this way.
///
/// A negative count changes nothing: taken unsigned it is past the vector's maximum size, so the resize throws
/// before any row is made (0x007AF3A0) and the alert is not reached.
fn set_num_tactics(world: &mut World, m: &mut Machine, args: u8) -> Result<(), String> {
    let creature = m.pop_object()?;
    let count = m.pop_int()?;
    let alert = (if args >= 3 { m.pop_int()? } else { 0 }) != 0;
    let (Some(t), Ok(new)) = (PartyTactics::of_mut(world, creature), usize::try_from(count)) else {
        return Ok(());
    };
    let gained = new as i32 - t.rows().len() as i32;
    t.set_row_count(new);
    if alert && gained > 0 {
        world.tell(crate::gui::AlertRequest::TacticsSlots { creature, gained });
    }
    Ok(())
}

/// `IsPartyAIEnabled` (0x0066AC60): the party AI switch, 0 with no tactics.
fn is_party_ai_enabled(world: &World, m: &mut Machine) -> Result<(), String> {
    let creature = m.pop_object()?;
    let on = PartyTactics::of(world, creature).is_some_and(PartyTactics::party_ai);
    m.push(Value::Int(on.into()));
    Ok(())
}

/// `GetTacticPresetID` (0x00651650): the predefined preset the rows hold (`GetPresetId` 0x007ADAB0), 0 with none.
fn get_tactic_preset_id(world: &World, m: &mut Machine) -> Result<(), String> {
    let creature = m.pop_object()?;
    m.push(Value::Int(
        PartyTactics::of(world, creature).map_or(0, PartyTactics::preset_id),
    ));
    Ok(())
}

/// `AddTacticPresetID` (0x00651710): a predefined preset the creature may load (`AddPresetId` 0x007AF4E0).
fn add_tactic_preset_id(world: &mut World, m: &mut Machine) -> Result<(), String> {
    let creature = m.pop_object()?;
    let id = m.pop_int()?;
    if let Some(t) = PartyTactics::of_mut(world, creature) {
        t.add_preset_id(id);
    }
    Ok(())
}

/// `SetTacticPresetID` (0x006516B0): a predefined preset loaded ([`PartyTactics::load_predefined`]).
fn set_tactic_preset_id(game: &mut Game<'_>, m: &mut Machine) -> Result<(), String> {
    let creature = m.pop_object()?;
    let id = m.pop_int()?;
    through_functions(game, |f| PartyTactics::load_predefined(f, creature, id));
    Ok(())
}

/// `IsTacticEnabled` (0x0066ACC0): whether the row is in use ([`TacticRow::in_use`]).
fn is_tactic_enabled(world: &World, m: &mut Machine) -> Result<(), String> {
    push_row_value(world, m, Value::Int(0), |r| Value::Int(r.in_use().into()))
}

/// `GetTacticTargetType` (0x0066AD80).
fn get_tactic_target_type(world: &World, m: &mut Machine) -> Result<(), String> {
    push_row_value(world, m, Value::Int(0), |r| Value::Int(r.target()))
}

/// `GetTacticCondition` (0x0066AEA0).
fn get_tactic_condition(world: &World, m: &mut Machine) -> Result<(), String> {
    push_row_value(world, m, Value::Int(0), |r| Value::Int(r.condition()))
}

/// `GetTacticCommand` (0x0066AFC0).
fn get_tactic_command(world: &World, m: &mut Machine) -> Result<(), String> {
    push_row_value(world, m, Value::Int(0), |r| Value::Int(r.command()))
}

/// `GetTacticCommandParam` (0x0066B050).
fn get_tactic_command_param(world: &World, m: &mut Machine) -> Result<(), String> {
    push_row_value(world, m, Value::Int(0), |r| Value::Int(r.command_param()))
}

/// `GetTacticTargetObject` (0x0066AE10): the row's target follower word as an object
/// ([`super::row::NamedFollower::word`]), 0 with no row.
fn get_tactic_target_object(world: &World, m: &mut Machine) -> Result<(), String> {
    push_row_value(world, m, Value::Object(0), |r| {
        Value::Object(r.target_follower().word())
    })
}

/// `GetTacticConditionObject` (0x0066AF30): the row's condition follower word as an object, OBJECT_INVALID with no
/// row.
fn get_tactic_condition_object(world: &World, m: &mut Machine) -> Result<(), String> {
    push_row_value(world, m, Value::Object(OBJECT_INVALID), |r| {
        Value::Object(r.condition_follower().word())
    })
}

/// `GetTacticCommandItemTag` (0x006614F0): the tag of the item a Use Item row uses, "" with no row.
fn get_tactic_command_item_tag(world: &World, m: &mut Machine) -> Result<(), String> {
    push_row_value(world, m, Value::String("".into()), |r| {
        Value::String(r.item_tag().into())
    })
}

/// `SetTacticEntry` (0x006615F0): one row's on, target, condition, command and parameter, written only when the
/// follower AI may use the condition, its base, the target and the command, and the command is valid for the row
/// ([`Offers::command_valid`]); refused, nothing changes and nothing is said. Nothing is pushed.
///
/// The exe hands the validity test the base condition's `FollowerAI` flag where the screen hands the base's row
/// (0x00661799): 1 for a write that passes the flags, and table 139's row 1 has no AOE filter, so a script's write
/// is never filtered by area. The item is "none" (0x0066179D), so the Use Item fall-back never runs.
fn set_tactic_entry(game: &mut Game<'_>, m: &mut Machine) -> Result<(), String> {
    let creature = m.pop_object()?;
    let index = m.pop_int()?;
    let written = TacticRow {
        enabled: m.pop_int()? != 0,
        target: m.pop_int()?,
        condition: m.pop_int()?,
        command: m.pop_int()?,
        command_param: m.pop_int()?,
        ..TacticRow::default()
    };
    if tactic_entry_allowed(game, creature, &written)
        && let Some(t) = PartyTactics::of_mut(game.world, creature)
    {
        t.write_row(index, &written);
    }
    Ok(())
}

/// The tests `SetTacticEntry` makes of a row before writing it (0x00661714 to 0x006617C2). With no tables nothing
/// is allowed: every flag stays 0.
fn tactic_entry_allowed(game: &Game<'_>, creature: u32, written: &TacticRow) -> bool {
    let Some(data) = game.tables else { return false };
    let offers = Offers::new(game.world, data);
    let base = offers.base_of(written.condition);
    // Table 139 is read only for a base of 0 or more (`JL` at 0x00661740).
    let base_allowed = base >= 0 && offers.follower_ai(TacticsTable::BaseConditions, base);
    offers.follower_ai(TacticsTable::Conditions, written.condition)
        && base_allowed
        && offers.follower_ai(TacticsTable::TargetTypes, written.target)
        && offers.follower_ai(TacticsTable::Commands, written.command)
        && offers.command_valid(
            creature,
            written.target,
            i32::from(base_allowed),
            written.command,
            written.command_param,
            None,
        )
}

impl Functions<'_> {
    pub(crate) fn get_num_tactics(&self, m: &mut Machine) -> Result<(), String> {
        get_num_tactics(self.game.world, m)
    }

    pub(crate) fn set_num_tactics(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        set_num_tactics(self.game.world, m, args)
    }

    pub(crate) fn is_party_ai_enabled(&self, m: &mut Machine) -> Result<(), String> {
        is_party_ai_enabled(self.game.world, m)
    }

    pub(crate) fn get_tactic_preset_id(&self, m: &mut Machine) -> Result<(), String> {
        get_tactic_preset_id(self.game.world, m)
    }

    pub(crate) fn add_tactic_preset_id(&mut self, m: &mut Machine) -> Result<(), String> {
        add_tactic_preset_id(self.game.world, m)
    }

    pub(crate) fn set_tactic_preset_id(&mut self, m: &mut Machine) -> Result<(), String> {
        set_tactic_preset_id(&mut self.game, m)
    }

    pub(crate) fn is_tactic_enabled(&self, m: &mut Machine) -> Result<(), String> {
        is_tactic_enabled(self.game.world, m)
    }

    pub(crate) fn get_tactic_target_type(&self, m: &mut Machine) -> Result<(), String> {
        get_tactic_target_type(self.game.world, m)
    }

    pub(crate) fn get_tactic_condition(&self, m: &mut Machine) -> Result<(), String> {
        get_tactic_condition(self.game.world, m)
    }

    pub(crate) fn get_tactic_command(&self, m: &mut Machine) -> Result<(), String> {
        get_tactic_command(self.game.world, m)
    }

    pub(crate) fn get_tactic_command_param(&self, m: &mut Machine) -> Result<(), String> {
        get_tactic_command_param(self.game.world, m)
    }

    pub(crate) fn get_tactic_target_object(&self, m: &mut Machine) -> Result<(), String> {
        get_tactic_target_object(self.game.world, m)
    }

    pub(crate) fn get_tactic_condition_object(&self, m: &mut Machine) -> Result<(), String> {
        get_tactic_condition_object(self.game.world, m)
    }

    pub(crate) fn get_tactic_command_item_tag(&self, m: &mut Machine) -> Result<(), String> {
        get_tactic_command_item_tag(self.game.world, m)
    }

    pub(crate) fn set_tactic_entry(&mut self, m: &mut Machine) -> Result<(), String> {
        set_tactic_entry(&mut self.game, m)
    }
}

#[cfg(test)]
mod tests {
    use super::super::contract_tests::{call, party, set_entry};
    use crate::scripting::commands::names::{
        GET_TACTIC_COMMAND, GET_TACTIC_COMMAND_ITEM_TAG, GET_TACTIC_COMMAND_PARAM, GET_TACTIC_CONDITION,
        GET_TACTIC_CONDITION_OBJECT, GET_TACTIC_TARGET_OBJECT, GET_TACTIC_TARGET_TYPE, IS_TACTIC_ENABLED,
        SET_NUM_TACTICS,
    };
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use Value::{Int as I, Object as O};

    /// Every row getter counts rows from 1 (`EntryOf` 0x007ADCF0, the index less 1 unsigned): row 0, a row past the end
    /// and an object with no tactics answer the getter's default, and each pushes one value.
    #[test]
    fn the_row_getters_count_from_1_and_answer_their_default_without_a_row() {
        let (mut w, hero, a, _) = party();
        set_entry(&mut w, a, 1, [1, 3, 10, 2, 0]);
        let getters: &[(u16, Value, Value)] = &[
            (GET_TACTIC_TARGET_TYPE, I(3), I(0)),
            (GET_TACTIC_CONDITION, I(10), I(0)),
            (GET_TACTIC_COMMAND, I(2), I(0)),
            (GET_TACTIC_COMMAND_PARAM, I(0), I(0)),
            (IS_TACTIC_ENABLED, I(1), I(0)),
            (GET_TACTIC_TARGET_OBJECT, O(0), O(0)),
            (GET_TACTIC_CONDITION_OBJECT, O(0), O(OBJECT_INVALID)),
            (
                GET_TACTIC_COMMAND_ITEM_TAG,
                Value::String("".into()),
                Value::String("".into()),
            ),
        ];
        let placeable = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            OBJECT_INVALID,
            crate::math::Vec3::ZERO,
        );
        for (command, row_1, default) in getters {
            assert_eq!(
                call(&mut w, hero, *command, &[O(a), I(1)]),
                std::slice::from_ref(row_1),
                "{command} row 1"
            );
            for (who, index) in [(a, 0), (a, 5), (a, -1), (placeable, 1)] {
                assert_eq!(
                    call(&mut w, hero, *command, &[O(who), I(index)]),
                    std::slice::from_ref(default),
                    "{command} {who} {index}"
                );
            }
        }
    }

    /// `SetNumTactics` (0x0066D600) pops its third argument only when the call has three: with two, the count is set
    /// and no alert asked for.
    #[test]
    fn set_num_tactics_with_two_arguments_asks_for_no_alert() {
        let (mut w, hero, a, _) = party();
        assert_eq!(call(&mut w, hero, SET_NUM_TACTICS, &[O(a), I(8)]), []);
        assert!(w.told::<crate::gui::AlertRequest>().is_empty());
        assert_eq!(
            super::super::party_tactics::PartyTactics::of(&w, a)
                .unwrap()
                .rows()
                .len(),
            8
        );
    }
}
