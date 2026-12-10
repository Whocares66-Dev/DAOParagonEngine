use super::{
    ActionHost, KIND_ATTACK, KIND_DESELECT, KIND_SELECT, KIND_TALK, KIND_USE, get_primary_action_kind,
    get_secondary_action_kind, hostile_target_of_creature,
};
use crate::game::combat::{hostile_to, is_creature};
use crate::game::commands::{ATTACK, CommandData, START_CONVERSATION};
use crate::scripting::commands::Functions;
use crate::scripting::event_types::order_received as order_received_event;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::interact::use_order;
use crate::world::state::object::ObjectType;

/// The effects flag that bars the player's orders (`GetSelectionFiltered(0x80, ..)`).
const BARS_ORDERS: i32 = 0x80;

/// EVENT_TYPE_ORDER_RECEIVED (`Orders::OrderReceived` 0x007F6370 makes the event 0x5A).
#[cfg(test)]
pub(crate) const ORDER_RECEIVED: i32 = order_received_event::KIND;

/// The creature's body bag at all, where it is still in the world, for a use of the corpse.
fn body_bag(world: &World, creature: u32) -> Option<u32> {
    Some(crate::game::combat::body_bag::body_bag(world, creature)).filter(|&b| b != OBJECT_INVALID)
}

/// do not bar orders (`CCParty::GetSelectionFiltered(0x80)`). `secondary` is the call's third argument: which of the
/// placeable's two actions a use takes. The orders run their events at once through `f`'s scripts and read commands.gda
/// through `f.data`.
///
/// - 3: the first member talks to it (`Orders::Talk` 0x007F64C0, [`talk_order`]); nothing with no member.
/// - 4: every member is ordered to attack it (`Orders::Attack`, which clears what it was doing), and its attack target
///   (the combat data's +4) becomes it at once.
/// - 5, 6: the target is selected alone, or taken out of the selection.
/// - 8: a corpse is swapped for its body bag (+0x790, when that is a placeable still there); then, with a member and an
///   action of the target's (slot 0x100) that is not 0, the first member is ordered to use it (`Orders::UseObject`)
///   with that action.
/// - any other kind: nothing.
pub fn perform_action_on_target(f: &mut Functions<'_>, target: u32, kind: i32, secondary: bool) {
    let members = crate::game::party::selection::selection_filtered(f.game.world, f.game.tables(), BARS_ORDERS);
    match kind {
        KIND_TALK => {
            if let Some(&speaker) = members.first() {
                talk_order(f, speaker, target);
            }
        }
        KIND_ATTACK => {
            for member in members {
                attack_order(f, member, target);
                // The member's combat data's attack target (+0xC60's +4), written after the order (0x00712A60).
                if let Some(m) = f.game.world.creature_mut(member) {
                    m.combat.set_attack_target(Some(target));
                }
            }
        }
        KIND_SELECT => {
            crate::game::party::selection::select(&mut f.game, target, false);
        }
        KIND_DESELECT => crate::game::party::selection::deselect(f.game.world, target),
        KIND_USE => {
            let mut used = target;
            if is_creature(f.game.world, target)
                && f.game.world.creature_dead(target)
                && let Some(bag) = body_bag(f.game.world, target)
                && f.game.world.get(bag).is_some_and(|b| b.kind == ObjectType::Placeable)
            {
                used = bag;
            }
            // The action is the target's slot 0x100 (0x00712C98): a placeable's row, and for a creature (a corpse not
            // swapped for its bag, CCCreature's slot answers) 0, which orders no use.
            let action = if is_creature(f.game.world, used) {
                0
            } else {
                crate::world::objects::placeable::placeable_action(
                    f.game.world,
                    f.game.tables,
                    used,
                    usize::from(secondary),
                )
            };
            if let Some(&user) = members.first()
                && action != 0
            {
                use_order(f, used, user, action);
            }
        }
        _ => {}
    }
}

/// `PerformPrimaryActionOnTargetUnderCursor` (0x007132B0): the primary kind of the cursor's object, carried out.
pub fn perform_primary_action(f: &mut Functions<'_>, host: &dyn ActionHost, target: u32) {
    let kind = get_primary_action_kind(f.game.world, host, target);
    perform_action_on_target(f, target, kind, false);
}

/// `PerformSecondaryActionOnTargetUnderCursor` (0x00713300) and `PerformSecondaryActionOnTarget` (0x00713390): the
/// secondary kind of the object, carried out with the secondary action of a placeable.
pub fn perform_secondary_action(f: &mut Functions<'_>, host: &dyn ActionHost, target: u32) {
    let kind = get_secondary_action_kind(f.game.world, host, target);
    perform_action_on_target(f, target, kind, true);
}

/// `PerformUseObjectMessage` (0x0070BC60): `Orders::UseObject(user, object, action)` with the message's three fields,
/// whatever the object or the action (the loot panel's Close sends action 2).
pub fn perform_use_object(f: &mut Functions<'_>, user: u32, object: u32, action: i32) {
    // 0x0070BC83: `CALL Orders::UseObject` with the message's user, object and action, unchecked.
    use_order(f, object, user, action);
}

/// `Orders::Attack` (0x007F6410, read 2026-11-06): for a creature (`GetCreatureById`, `007f6445 TEST EDI,EDI / JZ
/// 0x007f649c`), `QueuePlayerCommand(1, {object 0 the target}, front 1)` (0x0073D060, its front passed on: `0073d068
/// PUSH 0x1 (+8) / PUSH -0x1 (override) / PUSH 0x1 (player issued) / PUSH 0x0 (static) / PUSH EAX (front)`): the
/// player's ATTACK, PLAYER_COMMAND_ADDED raised, commands.gda's row 1 soft clear (static commands and an
/// uninterruptible command under way kept), the attack in front of the queue; then `Orders::OrderReceived`
/// ([`order_received`]). No test of the member's life: the selection it comes from is the caller's. A placeable's
/// Destroy (`Orders::UseObject`'s action 4) comes here too.
pub(crate) fn attack_order(f: &mut Functions<'_>, member: u32, target: u32) {
    if !is_creature(f.game.world, member) {
        return;
    }
    let order = CommandData {
        kind: ATTACK,
        ints: vec![0],
        objects: vec![target],
        ..CommandData::default()
    };
    crate::game::commands::queue::queue_player_command(&mut f.game, member, order, true);
    order_received(f, member, target);
}

/// `Orders::OrderReceived` (0x007F6370): EVENT_TYPE_ORDER_RECEIVED (90), creator the ordered creature, target the
/// object (-1 for a move), run at once on the creature's script (`CCObject::RunEventScript`,
/// [`Functions::run_event_script`]). No script of the game handles it (DAOLib dev/PARTY.md); an add-in's may.
pub fn order_received(f: &mut Functions<'_>, creature: u32, object: u32) {
    let received = order_received_event::order(creature, object);
    f.run_event_script(creature, received);
}

/// The primary click's talk (`Orders::Talk` 0x007F64C0, ID 21387, read 2026-11-06): speaker and target must both be
/// creatures (`GetCreatureById`), and not hostile (`IsCreatureHostile(target, speaker)`, `007f64fd CALL 0x0064b900 /
/// TEST EAX,EAX / JNZ 0x007f653d`). A target at AI level 0 (+0x2B0) is raised to 1 (`007f6506 CMP dword ptr
/// [EDI+0x2b0],EAX / JNZ 0x007f6522 / PUSH 0x1 / PUSH EDI / CALL 0x0064b480`, `ScriptBackend::ForScript_SetAILevel`,
/// the lock respected and not set), so it is updated while the speaker walks to it. The speaker is given
/// `CommandStartConversation` (`CCCreature::QueueStartConversation` 0x0069EE80, ID 14349: type 18, object 0 the target,
/// string 0 empty, so the target's own conversation) through `QueueNewCommand(18, .., front 0, static 0, player 0,
/// override -1)` (`0069eef8 PUSH 0x1 / PUSH -0x1 / PUSH 0x0 (player issued) / PUSH EDX / PUSH EAX / PUSH ESI / PUSH
/// 0x12`): not the player's, so no PLAYER_COMMAND_ADDED, and commands.gda's row 18 (2 in both columns) hard-clears
/// first, static commands kept: a second click does not queue a second conversation. Then `Orders::OrderReceived`.
fn talk_order(f: &mut Functions<'_>, speaker: u32, target: u32) {
    if !is_creature(f.game.world, speaker)
        || !is_creature(f.game.world, target)
        || hostile_to(f.game.world, target, speaker)
    {
        return;
    }
    if f.game.world.activity(target).is_some_and(|t| t.ai_level.level == 0) {
        crate::ai::ai_level::for_script_set_ai_level(f.game.world, target, 1);
    }
    let order = CommandData {
        kind: START_CONVERSATION,
        objects: vec![target],
        strings: vec![String::new()],
        ..CommandData::default()
    };
    crate::game::commands::queue::queue_new_command(&mut f.game, speaker, order, -1, false);
    order_received(f, speaker, target);
}

/// `SelectHostileUnderCursorMessage` (0x00712DE0, ID 16282's neighbour): the select button's release over a hostile.
/// For each selected member whose orders are not barred, in turn: where the controlled creature (not the member, the
/// exe asks for its id each time) is going for a hostile one ([`hostile_target_of_creature`], 0x00710B60), the primary
/// action under the cursor is performed again (the message `PerformPrimaryActionOnTargetUnderCursor` to the mode: every
/// selected member attacks); then the member's attack target is the cursor's object.
pub fn select_hostile_under_cursor(f: &mut Functions<'_>, host: &dyn ActionHost, cursor_object: u32) {
    for member in crate::game::party::selection::selection_filtered(f.game.world, f.game.tables(), BARS_ORDERS) {
        let controlled = crate::game::party::selection::controlled(f.game.world.party_state());
        if hostile_target_of_creature(f.game.world, controlled).is_some() {
            perform_primary_action(f, host, cursor_object);
        }
        if let Some(m) = f.game.world.creature_mut(member) {
            m.combat.set_attack_target(Some(cursor_object));
        }
    }
}
