//! Weapon draws and sheathes and their combat tree changes.

use crate::game::commands::CommandData;

/// The draw and the sheathing of anim_combat: 100 enter, 101 exit, 110, 111 their unarmed ones and 177, 178 their quick
/// ones, which the commands use while the combat state is set (lib-agent-2, sheathe.md, sub-action 48).
pub const DRAWS: [i32; 6] = [
    DRAW_ANIMATION,
    SHEATHE_ANIMATION,
    UNARMED_DRAW_ANIMATION,
    UNARMED_SHEATHE_ANIMATION,
    QUICK_DRAW_ANIMATION,
    QUICK_SHEATHE_ANIMATION,
];

/// anim_combat 108 `equip` and 109 `unequip`: the draw and the sheathe of a creature on the move, the upper body's
/// override clips of its weapon style's overlay tree (lib-agent-2, ANIMATION.md "Drawing", 0x00696B50(row, 0, 3.0)).
pub const UPPER: [i32; 2] = [EQUIP_ROW, UNEQUIP_ROW];

const EQUIP_ROW: i32 = 108;

/// The length of sub-action 48's clip step: `L - L * 20 / 100` in integer milliseconds.
pub fn stance_step(seconds: f32) -> f32 {
    let ms = (seconds * 1000.0).round() as i32;
    (ms - ms * 20 / 100) as f32 / 1000.0
}

/// anim_combat 100 `enter`, the draw's animation (`DrawOrSheathe` 0x007A26E0: `CMP EBP, 0x64` at 0x007A28EF).
pub(super) const DRAW_ANIMATION: i32 = 100;
/// anim_combat 101 `exit`, the sheathe's animation (`CMP EBP, 0x65` at 0x007A28F9).
pub(super) const SHEATHE_ANIMATION: i32 = 101;
/// anim_combat 177 `quick_enter`, the draw's animation while the combat state is set (`MOV EBP, 0xB1` at 0x007A281C).
pub const QUICK_DRAW_ANIMATION: i32 = 177;
/// anim_combat 178 `quick_exit`, the sheathe's animation while the combat state is set (`MOV EBP, 0xB2` at 0x007A2828).
pub(super) const QUICK_SHEATHE_ANIMATION: i32 = 178;
/// What the unarmed draw is above the draw (`LEA EBX, [EBP + 0xA]` at 0x007A28F4): anim_combat 110 `unarmed_enter`.
const UNARMED_OFFSET: i32 = 10;
/// anim_combat 110 `unarmed_enter`, played for a draw the creature has no clip for (0x007A28F4).
pub(super) const UNARMED_DRAW_ANIMATION: i32 = DRAW_ANIMATION + UNARMED_OFFSET;
/// anim_combat 111 `unarmed_exit`, played for a sheathe the creature has no clip for (`MOV EBX, 0x6F` at 0x007A28FE).
pub(super) const UNARMED_SHEATHE_ANIMATION: i32 = 111;

/// Sub-action 48's skip (`DrawOrSheathe` 0x007A26E0, at 0x007A273A): flag 0 of its data set and the combat state 1
/// (`IsInCombat`, 0x006A2580) end it at once.
pub fn stance_skipped(flag0: bool, combat_state: crate::game::combat::combat_data::CombatState) -> bool {
    flag0 && combat_state.is_in_combat()
}

/// What sub-action 48 does for a change of stance once it is not done at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StanceStep {
    /// The row's clip as sub-action 37 with its flag 3 set (0x007A28B8), then sub-action 5 with its flag 0 at the back
    /// (0x007A28CB), which takes the creature's temporary trees off (`RemoveTemporaryAnimationTrees` 0x006B5D00: the
    /// trees applied with their flag, a deathblow's sync tree, `DeathblowStart` 0x00745E10;
    /// [`crate::game::carry_out::queue_temporary_trees_removal`]).
    Clip(i32),
    /// No clip for the row: both hands' drawn bytes are set to the new state at once (`SetWeaponsDrawn`, 0x007A28E8),
    /// then the unarmed row's clip is sub-action 37 (0x007A295E) where the creature has one, else the combat trees
    /// follow the new state (`SetCombatTrees(!drawn)`, 0x007A296D).
    Hands { unarmed: Option<i32> },
}

/// Sub-action 48's change of stance (`DrawOrSheathe` 0x007A26E0): `drawn` the state asked (the draw, row 100, or the
/// sheathe, 101), `combat_state` the creature's (`[[+0xC60]]`, whatever it is but 0 makes the quick rows: 0x007A2815),
/// `has_row` `CCCreature::HasAnimation` (0x00694E70). The unarmed row is only for rows 100 and 101 (0x007A28F2,
/// 0x007A28F4: `EBX` is 0 for 177 and 178; a row 0 is not an animation the trees have, so the creature has none).
pub fn draw_or_sheathe_step(
    drawn: bool,
    combat_state: crate::game::combat::combat_data::CombatState,
    has_row: impl Fn(i32) -> bool,
) -> StanceStep {
    let base = if drawn { DRAW_ANIMATION } else { SHEATHE_ANIMATION };
    let row = match (!combat_state.is_out(), drawn) {
        (true, true) => QUICK_DRAW_ANIMATION,
        (true, false) => QUICK_SHEATHE_ANIMATION,
        (false, _) => base,
    };
    if has_row(row) {
        return StanceStep::Clip(row);
    }
    let unarmed = match row {
        DRAW_ANIMATION => Some(UNARMED_DRAW_ANIMATION),
        SHEATHE_ANIMATION => Some(UNARMED_SHEATHE_ANIMATION),
        _ => None,
    };
    StanceStep::Hands {
        unarmed: unarmed.filter(|r| has_row(*r)),
    }
}

/// `CSSubActionHandler::DrawOrSheathe` (0x007A26E0), after the command's optional in-combat skip and
/// direction choice. An active overlay of the same direction skips the change. A missing clip changes both hands
/// immediately, even if an unarmed clip follows. A weapon clip leaves that to its equip events. Both clips
/// run the first play of sub-action 37 (0x007A4390) with the default blend and the fourth argument set.
pub fn play_stance(
    world: &mut crate::world::World,
    data: &dyn crate::world::game::Data,
    object: u32,
    drawn: bool,
    overlay: Option<i32>,
    has_row: impl Fn(i32) -> bool,
) -> Option<StanceStep> {
    let combat = &world.creature(object)?.combat;
    if stance_already(drawn, combat.weapons_drawn(), overlay) {
        return None;
    }
    let step = draw_or_sheathe_step(drawn, combat.state(), has_row);
    crate::game::carry_out::queue_temporary_trees_removal(world, object, step);
    let row = match step {
        StanceStep::Clip(row) => row,
        StanceStep::Hands { unarmed } => {
            if let Some(o) = world.creature_mut(object) {
                o.combat
                    .set_weapons_drawn(drawn, crate::game::combat::combat_data::DrawnHand::Both);
            }
            let Some(row) = unarmed else { return Some(step) };
            row
        }
    };
    let blend = crate::game::commands::animation::Blend::DEFAULT.code();
    crate::animation::play::played(world, data, object, row, 1.0, blend, true);
    Some(step)
}

/// What `CCCreature::Play` (0x006AA7E0) asks 0x006A7F30 for the combat trees with a row: on with the enter rows 100 and
/// 110, off with the exit rows 101 and 111, nothing for any other.
pub fn combat_trees_asked_by(row: i32) -> Option<bool> {
    match row {
        100 | 110 => Some(true),
        101 | 111 => Some(false),
        _ => None,
    }
}

/// A Sheathing command's asked state (int 0 of 0 sheathes, 1 draws, any other toggles), `was` the state now.
pub fn sheathing_drawn(command: &CommandData, was: bool) -> bool {
    match command.ints.first().copied().unwrap_or(0) {
        0 => false,
        1 => true,
        _ => !was,
    }
}

/// The draw or sheathe over the legs (`0x007A4F90` with its overlay set): row 108 or 109 on the upper body.
pub fn overlay_row(drawn: bool) -> i32 {
    if drawn { EQUIP_ROW } else { UNEQUIP_ROW }
}

/// The weapon events a draw or sheathing clip has passed: those at or before `seen` seconds into it, after the `fired`
/// already raised (the events are in time order).
pub fn events_due(events: &[(f32, i32)], fired: usize, seen: f32) -> &[(f32, i32)] {
    let rest = events.get(fired..).unwrap_or(&[]);
    let n = rest.iter().take_while(|(at, _)| *at <= seen).count();
    &rest[..n]
}

/// Sub-action 48's skip when the other half of a draw or sheathe is already under way
/// (`CSSubActionHandler::DrawOrSheathe` 0x007A26E0): a draw (row 100) is done at once if the weapons are drawn, or if
/// 108 `equip` has weight (the overlay is drawing); a sheathe (row 101) if they are sheathed, or if 109 `unequip` has
/// weight. `overlay` is the row of the upper-body overlay under way, if any.
pub fn stance_already(draw: bool, weapons_drawn: bool, overlay: Option<i32>) -> bool {
    weapons_drawn == draw || overlay == Some(overlay_row(draw))
}

/// The animation row whose end can take the combat trees away: 109 `unequip` (the 0x6D `FadeOutFinishedAnimation`
/// compares).
pub const UNEQUIP_ROW: i32 = 109;

/// `CCCreature::FadeOutFinishedAnimation` (0x006AA8F0, read whole): a finished animation of row 109 (`unequip`, the
/// `CMP` with 0x6D on `AnimationEvent::GetAnimationId`) on a creature not in combat (`IsInCombat` 0x006A2580: the
/// combat state 1) whose weapons are not drawn (`CCCombatData::WeaponsDrawn`) turns the combat trees off
/// (`SetCombatTrees(0)` 0x006A7F30). Any other row's end, the draw's 108 `equip` among them, leaves the trees as they
/// are.
pub fn finished_animation_ends_stance(
    row: i32,
    combat_state: crate::game::combat::combat_data::CombatState,
    unsheathed: bool,
) -> bool {
    row == UNEQUIP_ROW && !combat_state.is_in_combat() && !unsheathed
}

/// What `SetWeaponState` (0x007A4F90) is asked: a mode of 0 does nothing (0x007A4FBD), 2 sheathes and any other draws
/// (0x007A4FC8). The weapons wanted drawn, or none for the mode that does nothing.
pub fn weapon_state_wanted(mode: i32) -> Option<bool> {
    // `SetWeaponState` (0x007A4F90): the mode is tested for 0 (0x007A4FBD) and compared with 2 (0x007A4FC3).
    (mode != 0).then_some(mode != 2)
}

/// `SetWeaponState` with the weapons already as asked (0x007A4FDD taken): the combat flag (`CCCreature` +0xB29) already
/// `wanted` returns (0x007A509F), a weapon set record that is not `s_weaponSetNone` returns (0x007A50CC); otherwise
/// `SetCombatTrees(wanted)`: the argument, none if it makes no call.
pub fn as_asked_trees(combat_flag: bool, wanted: bool, has_weapon_set: bool) -> Option<bool> {
    (combat_flag != wanted && !has_weapon_set).then_some(wanted)
}

/// What `SetWeaponState`'s overlay path (0x007A4F90 with its overlay set, weapons not as asked) leaves the combat
/// trees: the argument of the last `SetCombatTrees` it makes, none if it makes none. With no animation for the draw or
/// sheathe row (`HasAnimation` false, 0x007A5002) the trees follow `wanted`; whether the overlay clip played or was
/// declined inside `PlayOverlayAnimation` changes nothing here. Then, unless in combat (`IsInCombat`, 0x007A502E) or
/// sheathing (0x007A5036), `SetCombatTrees(1)`.
pub fn overlay_path_trees(has_clip: bool, in_combat: bool, wanted: bool) -> Option<bool> {
    let after_clip = (!has_clip).then_some(wanted);
    if !in_combat && wanted { Some(true) } else { after_clip }
}
