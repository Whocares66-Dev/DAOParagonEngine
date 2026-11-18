//! The lists of abilities a template gives a creature, the lists a save gives it back, and the lists a save writes.
//!
//! - A template has a SpellList, a TalentList and a SkillList. They are given in that order, spells first, each in the
//!   file's order, every entry through `AddAbility` (`LoadTemplateAbilityLists` 0x0071F1F0), so a creature made from a
//!   template alone has each passive on from the moment its ability is read.
//! - A save holds the talents (0x3FB2), the spells (0x3FB1) and the skills (0x3FB3), each in its list's order, and the
//!   modes switched on (0x4054) in the order they were switched on; never the item abilities, which the party's pack gives
//!   again, and never a cooldown ([`saved_lists`], from `SaveToStruct` 0x0071BA40).
//! - A save's read gives the creature its template's lists and then the save's, all while it is being read from a save,
//!   so no passive goes on and no script is told; then the modes saved are switched on, quietly
//!   ([`load_from_struct`], `LoadFromStruct` 0x0071EDC0).

use super::giving::Acquisition;
use super::held::{Abilities, AbilityType};
use crate::game::Game;

/// The number a template's list entry reads as when it has no ability (`PUSH -0x1` at 0x0071ED66, the default of
/// `CResGFF::ReadFieldINT`, and the test at 0x0071ED7A): passed over.
pub const NO_TEMPLATE_ABILITY: i32 = -1;

/// A template's three lists in the order they are given (`LoadTemplateAbilityLists` 0x0071F1F0): `list` answers the
/// numbers of a type's list (2 SpellList's SpellNumbers, 1 TalentList's TalentNumbers, 3 SkillList's SkillIDs), each list
/// read in its order (`LoadTemplateAbilityList` 0x0071ECD0) and its empty entries passed over.
pub fn template_ability_order<L: IntoIterator<Item = i32>>(
    mut list: impl FnMut(i32) -> L,
) -> impl Iterator<Item = i32> {
    [AbilityType::Spell, AbilityType::Talent, AbilityType::Skill]
        .map(|kind| list(kind.number()))
        .into_iter()
        .flatten()
        .filter(|&n| n != NO_TEMPLATE_ABILITY)
}

/// A creature's template abilities given, in the order [`template_ability_order`] made: each through
/// [`giving::add_ability`](super::giving::add_ability), the passives on unless the creature is being read from a save. An ability listed twice is
/// given once.
pub fn give_template_abilities(game: &mut Game<'_>, creature: u32, abilities: &[i32], how: Acquisition) {
    for &ability in abilities {
        crate::game::abilities::giving::add_ability(game, creature, ability, None, how);
    }
}

/// The lists a save writes of a creature's abilities: its talents, its spells and its skills, each in its order; the item
/// abilities are not saved (the enable bytes at 0x00B174A0 are 1, 1, 1, 0).
pub fn saved_lists(abilities: &Abilities) -> [Vec<i32>; 3] {
    [AbilityType::Talent, AbilityType::Spell, AbilityType::Skill].map(|kind| abilities.of_type(kind).to_vec())
}

/// `CCCreatureStats::LoadFromStruct` (0x0071EDC0): a save's lists given back, the talents, then the spells, then the
/// skills (the field ids at 0x00B17490), each element through `AddAbility` while the creature is being read from a save;
/// an ability whose row the install no longer has is not given. Then the modal list is emptied (0x0071EE9E) and each
/// saved mode switched on through `Engine_SetModalAbilityGUI(ability, 1, 1)` (0x0071EEC5), quietly; a mode is not an
/// ability given, so a mode the lists lack is not added to them.
///
/// The read's two other calls are the caller's, from the same record: `CreatureProperties::Load` (0x0071EDE2) and
/// `CreatureAbilities::LoadQuickbars` (0x0071EEE2). The modal list is emptied here only where the save has the field
/// 0x4054 in the exe (0x0071EE75); a creature restored was made just before and has no mode on, so the clear changes
/// nothing either way.
pub fn load_from_struct(
    game: &mut Game<'_>,
    creature: u32,
    talents: &[i32],
    spells: &[i32],
    skills: &[i32],
    modal: &[i32],
) {
    for &ability in talents.iter().chain(spells).chain(skills) {
        crate::game::abilities::giving::add_ability(game, creature, ability, None, Acquisition::FromSave); // CALL 0x0071EE48
    }
    let Some(o) = game.world.get_mut(creature) else {
        return;
    };
    o.creature.modal.clear(); // CALL 0x0071EE9E
    for &ability in modal {
        crate::game::combat::modal::set_modal_ability(game, creature, ability, true, true); // CALL 0x0071EEC5
    }
}
