//! `Commands::SwitchWeaponSetsStart`: sub-action 22.

use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::sheathing::DRAW;
use crate::game::commands::CommandData;
use crate::game::commands::SUCCESSFUL;

/// `CommandSwitchWeaponSets`'s set when its int 0 is missing: the set after the active one (`ForScript_SwitchWeaponSet`'s -1).
const NEXT_WEAPON_SET: i32 = -1;

/// `Commands::SwitchWeaponSetsStart` (0x00743570): sub-action 22 (`PUSH 0x16` at 0x007435F2) on fresh data whose int 0 is the
/// command's (0x007435DC..0x007435E6), ForScript_SwitchWeaponSet ([`crate::game::items::switch_weapon_set`]); then, where the weapons were
/// drawn when the command began (`CCCombatData::WeaponsDrawn`, CALL 0x00743601, read before either sub-action runs), sub-action
/// 48 (`PUSH 0x30` at 0x0074364B) on fresh data whose int 0 is 1, a draw (0x00743631..0x0074363F) and no flag set. Both are
/// linked at the back and untimed (`PUSH 0`, `PUSH 0x1`, `PUSH 0` at 0x007435EB and 0x00743644). The draw is the Sheathing's
/// own (`CommandHost::sheathing`): done at once where the new set is drawn already, else its clip plays and ends the command,
/// as when the new set's style asks both hands drawn and the off hand is not. The new set's models are the figure's redraw's,
/// as `OnItemEquipped` rebuilds the model (0x006C16E0). 0x007435A6: the object's creature cast (slot 0x10) null, the start
/// answers 0 and adds no sub-action: anything but a creature does nothing and the command ends in success with no sub-action
/// to run (`CCObject::StepCommands` 0x0073D320).
pub(super) fn switch_weapon_sets_start<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    command: &CommandData,
) {
    let (object, now) = (cx.object, cx.now);
    let Some(drawn) =
        cx.f.world
            .get(object)
            .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
            .map(crate::world::creature::drawn_weapons::weapons_drawn)
    else {
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    };
    let set = command.ints.first().copied().unwrap_or(NEXT_WEAPON_SET);
    crate::game::items::switch_weapon_set(cx.f, object, set);
    if !drawn {
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    }
    let draw = CommandData {
        ints: vec![DRAW],
        ..CommandData::default()
    };
    host.sheathing(cx.f.world, object, &draw, now);
}
