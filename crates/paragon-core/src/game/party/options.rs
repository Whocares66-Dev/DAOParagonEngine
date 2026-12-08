//! `CCParty`'s run/walk and hold-positions keys.

use crate::world::World;

/// The run/walk key (`CCParty::HandleMessage_ToggleRunWalkMessage` 0x0062EC60): flips the party's run/walk toggle
/// (+0x4A8) and answers that it took the message.
pub fn handle_message_toggle_run_walk_message(world: &mut World) -> bool {
    world.party_state_mut().run = !world.party_state().run;
    true
}

/// The hold key (`CCParty::HandleMessage_ToggleHoldPartyMessage` 0x0062F1F0): sets the party's HoldPositions attribute
/// (+0xA4) to the opposite of its value (its byte +0xC, 0x00838210; the set through the attribute's slot +0x54, whose
/// observers the interface's tree follows, `gui.rs`'s copy into `tree.hold`), and answers that it took the message.
pub fn handle_message_toggle_hold_party_message(world: &mut World) -> bool {
    world.party_state_mut().hold = !world.party_state().hold;
    true
}
