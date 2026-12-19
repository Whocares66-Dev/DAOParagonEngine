//! A weapon switch's own step (sub-action 22, `CSSubActionHandler::SwitchWeaponSet` 0x007A1ED0).
//!
//! For the game: the creature's other weapon set made the active one, as a script's CommandSwitchWeaponSets and the
//! quick bar's set button ask. The command's start (`Commands::SwitchWeaponSetsStart` 0x00743570,
//! [`crate::game::carry_out::sub_actions`]) puts this step on the list, and behind it the draw of the new set where the
//! weapons were drawn as the command began ([`super::sheathing`]). This step switches the set and is done at once; the
//! new set's models are the figure's redraw's, as `OnItemEquipped` rebuilds the model (0x006C16E0).

use crate::game::carry_out::step::{CommandHost, StepCx};
use crate::game::carry_out::sub_actions::Answer;
use crate::game::commands::INVALID_DATA;
use crate::game::items;

/// One run of the switch: `ForScript_SwitchWeaponSet` of the step's set ([`crate::game::items::switch_weapon_set`]),
/// applying the updated weapon-set animation trees immediately before returning done; -3 for an owner that is no
/// creature (its slot +0x10 null).
pub(super) fn switch_weapon_set<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, set: i32) -> Answer {
    let creature = cx
        .game
        .world
        .get(cx.object)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    if !creature {
        return Answer::Failed(INVALID_DATA);
    }
    items::switch_weapon_set(cx.game, cx.object, set);
    host.apply_cast_trees(cx.game.world);
    Answer::Done
}
