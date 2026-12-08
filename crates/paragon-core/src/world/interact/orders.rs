use crate::game::commands::CommandData;
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::world::state::object::ObjectType;

/// A placeable used by `user`: `Orders::UseObject` (0x007F6550), as a click gives it. Nothing for no object (`007f6578
/// CMP EBP,-0x1 / JZ 0x007f666e`; -1 alone). An action of 4, as a short (`007f6586 CMP BX,0x4 / JNZ 0x007f659c`), is an
/// attack, `Orders::Attack` (0x007F6410:
/// [`crate::interface::explore_actions::attack_order`](crate::gui::explore_actions::attack_order), which makes its own
/// creature test). Any other, for a creature user (`GetCreatureById` 0x005D58C0, `007f65b0 CMP EDI,ESI / JZ
/// 0x007f666e`): a use-object command of the player's (`QueuePlayerCommand(0x1f, object 0, int 0 the action & 0xFFFF,
/// front 0)`, `007f65f6 PUSH 0x0 / PUSH ESI / PUSH 0x1f / CALL 0x0073d060`, so PLAYER_COMMAND_ADDED is raised, with row
/// 31's add behaviour clearing what the user was doing), carried out by its walk to the placeable and EVENT_TYPE_USE to
/// its script; then EVENT_TYPE_PLACEABLE_ONCLICK (78, `007f662b MOV dword ptr [EAX+0x20],0x4e`) run at once on the
/// user's own script (`007f665f CALL 0x00698960`), its creator the user (+0x24), its target the placeable (+0x28), int
/// 0 the action (`007f6641 PUSH EBX / ... / CALL 0x00a5b710` on the event, ECX the event at `007f6645`): player_core
/// passes it on to its target (SignalEvent(GetEventTarget(ev), ev)). Last `Orders::OrderReceived` (0x007F6370,
/// `007f6666 CALL 0x007f6370`). The order's `action` (kept for GetPlaceableAction only by the use itself, once
/// sub-action 21 has checked it against the state's: `carry_out::use_object`) is the one the placeable's state
/// controller offers for its state (the app reads it from the install). The caller has checked [`super::interactive`].
pub fn use_order(f: &mut Functions<'_>, object: u32, user: u32, action: i32) {
    // Only -1 skips the order (`007f6578 CMP EBP,-0x1 / JZ 0x007f666e`; the message handler, 0x0070BC83, tests nothing
    // before it): OBJECT_INVALID is -1, so it is skipped.
    if object == u32::MAX {
        return;
    }
    let action = action & 0xFFFF;
    // 0x007F6550: `007f6586 CMP BX,0x4 / JNZ 0x007f659c`, before the user's creature test.
    if action == 4 {
        crate::gui::explore_actions::attack_order(f, user, object);
        return;
    }
    if !f.game.world.get(user).is_some_and(|u| u.kind == ObjectType::Creature) {
        return;
    }
    // Override -1: commands.gda's add behaviour of row 31, read through the game's tables (`queue_player_command`).
    crate::game::commands::queue::queue_player_command(
        &mut f.game,
        user,
        CommandData {
            kind: crate::game::commands::USE_OBJECT,
            ints: vec![action],
            objects: vec![object],
            ..CommandData::default()
        },
        false,
    );
    let mut click = EventData::new(PLACEABLE_ONCLICK);
    click.target = object;
    click.creator = user;
    click.data.set_ints(vec![action]);
    f.run_event_script(user, click);
    crate::gui::explore_actions::order_received(f, user, object);
}

/// EVENT_TYPE_PLACEABLE_ONCLICK (`Orders::UseObject` 0x007F6550 makes the event 0x4E).
const PLACEABLE_ONCLICK: i32 = 78;
