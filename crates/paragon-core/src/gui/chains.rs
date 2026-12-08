//! The level-up screen's ability lists (`GameModeController.FindAbilityChains <creature> <type> <mode>`, DAOLib's
//! lib-agent-2 reading, 2026-10-19, `0x00718090` to `0x0062E9C0`; the handler
//! `GameModeCharGen::HandleMessage_FindAbilityChainsMessage` 0x00719450): the abilities of a type (1 talents, 2 spells,
//! 3 skills) as a pre-order walk of the tree `PrereqAbility` makes of abi_base, filtered for a creature, each with the
//! state the screen shows: 1 it has it, 2 it could learn it now (`IsAbilityAvailable`, the one rule: combat.rs), 3 not
//! yet. The points left are the movie's own check.
//!
//! The walk (0x0062DCD0): a node with a record whose GUIType is not 12 (a hidden class ability) is listed; a child is
//! walked when its `ShowInCharGen` has a bit of the mode (1 chargen, 2 level-up, 4 spellbook), a GUIType 12 child only
//! if the creature has it, a GUIType whose `Flags` bit 0 is set only for a humanoid combat model, one whose `Ability`
//! is not 0 only for a creature that has that ability, and one that is an `Orphanage` only if the creature has the
//! ability itself. Row (AbilityGUIInfo +0x68, the attribute the AbilityGUIInfo constructor registers as "Row", set at
//! 0x0062DD74) is the chain's running index, Column (+0x78, "Column", set at 0x0062DD84) the depth not counting the
//! hidden parents. (DAOLib's CHARGEN.md has them the other way, from the names Data.cpp gave.) Siblings go in the order
//! of the list Build fills, the table's, which AddNodeRecursive (0x0062DB40) walks front to back.

mod table;
#[cfg(test)]
mod tests;
mod walk;

pub(crate) use table::build;
pub use walk::ability_chains;

use crate::scripting::commands::Functions;

/// One listed ability, as `GetAbilityAttributes` and the screen read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChainEntry {
    pub id: i32,
    pub use_type: i32,
    pub icon: String,
    pub gui_type: i32,
    pub prereq: i32,
    /// 1 has it, 2 can learn it now, 3 not yet.
    pub state: i32,
    /// AbilityGUIInfo "Row" +0x68: the chain's running index.
    pub row: i32,
    /// AbilityGUIInfo "Column" +0x78: the depth, not counting the hidden parents.
    pub column: i32,
}
/// `HandleMessage_FindAbilityChainsMessage` of `GameModeGUI` (0x00718090) and `GameModeCharGen` (0x00719450): the
/// message's list, or none when the id is not a creature (`GetCreatureById` 0x005D58C0, called at 0x007180A0 and
/// 0x0071945F, answers null for an id with no object or an object whose type is not 6; the handlers return false at
/// 0x007180A9 and 0x00719466 before `FindAbilityChains`), in which case the lists served so far stay as they are and
/// nothing is made.
pub fn handle_message_find_ability_chains_message(
    f: &mut Functions<'_>,
    creature: u32,
    kind: i32,
    mode: i32,
) -> Option<Vec<ChainEntry>> {
    let is_creature = f
        .game
        .world
        .get(creature)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    is_creature.then(|| ability_chains(f, creature, kind, mode))
}
