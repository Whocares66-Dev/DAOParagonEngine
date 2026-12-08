//! Asking for a conversation: what a script's BeginConversation asks of its target before any of the conversation runs.
//!
//! In order (`ScriptCommand::BEGINCONVERSATION` 0x0065D9A0, then `CCObject::BeginConversation` 0x006976B0): the name is
//! cut at its first '.'; the initiator becomes the controlled creature where it is the target itself; a target that
//! does not exist, is not active or is dead asks nothing; the file is the name given, else the target's own
//! conversation; then `GameModeDialogData::Create` (0x0068CEE0) opens it and the request for mode 4 is filed. The
//! command answers 1 once the request is filed: nothing of the conversation has run yet; its start line is chosen when
//! the game mode controller takes the request ([`crate::conversation::dialogue_mode`]).

use crate::world::World;

/// What `ScriptCommand::BEGINCONVERSATION` (0x0065D9A0) asks of the target (`CCObject::BeginConversation` 0x006976B0):
/// the initiator, the controlled creature where it is the target itself (the `CMP` at 0x0065DA99, the call at
/// 0x0065DAA5); none where the target does not exist (or is an area, the module or the party, which `GetObjectById`
/// 0x005D5BE0 does not find), is not active (`CCObject::IsActive` 0x00699FA0, slot 0x6C of its +0x70, at 0x0065DACD:
/// +0x2C5 set and no deactivation pending) or is dead (`ForScript_IsDead` 0x00695300): the command then answers 0 and
/// no conversation is asked for. `CCObject::BeginConversation` tests +0x2C5 and `ForScript_IsDead` again (0x006976E6,
/// 0x006976F3): both have passed by then, so they are tested once here.
pub fn begin_conversation_initiator(world: &World, initiator: u32, target: u32) -> Option<u32> {
    // 0x0065DA99 `cmp edx, [esp+0x14]; jnz`: initiator == target -> 0x0065DAA5 `call 0x005D5CA0`
    // (GetControlledCreatureId).
    let initiator = if initiator == target {
        crate::game::party::selection::controlled(world.party_state())
    } else {
        initiator
    };
    // 0x0065DAC0 `cmp esi, edi; jz push0` (GetObjectById null); 0x0065DACD `call [edx+0x6c]` (IsActive), 0x0065DACF
    // `test al, al; jz push0`; 0x0065DAD5 `call 0x00695300` (IsDead), 0x0065DADA `test eax, eax; jnz push0`.
    // `GetObjectById` (0x005D5BE0, called at 0x0065DAB9) answers its slot 0x18, null for an area, the module or the
    // party: `World::object`.
    world.object(target)?;
    let active = world
        .activity(target)
        .is_some_and(crate::world::state::activity::Activity::is_active);
    (active && !world.is_dead(target)).then_some(initiator)
}

/// An object's own conversation (`CCObject` +0x3D8, the template's `Conversation` lowered, `CCObject::ReadFields`
/// 0x0069AAD0; a creature's DialogResRef): none where it has none.
pub fn conversation_resref(world: &World, id: u32) -> Option<&str> {
    let dialog = &world.get(id)?.dialog;
    dialog.is_set().then_some(dialog.conversation.as_str())
}

/// Every object with a conversation of its own ([`conversation_resref`]), in id order.
pub fn with_conversation(world: &World) -> Vec<u32> {
    let mut ids: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| conversation_resref(world, id).is_some())
        .collect();
    ids.sort_unstable();
    ids
}

/// What `CCObject::BeginConversation` (0x006976B0) opens: the name given, else the object's own (0x00697709 `cmp
/// [edi+0x14], 0; jnz`, 0x0069771C `lea ecx, [esi+0x3d8]`).
pub fn conversation_to_open(world: &World, target: u32, named: &str) -> String {
    if named.is_empty() {
        conversation_resref(world, target).unwrap_or_default().to_owned()
    } else {
        named.to_owned()
    }
}

/// The conversation's name as BEGINCONVERSATION passes it: cut at its first '.' (`ECString::Left(find('.'))`,
/// 0x0065DA61).
pub fn conversation_name(named: &str) -> &str {
    named.split('.').next().unwrap_or(named)
}
