//! `CCParty`'s run/walk and hold-positions keys.

use crate::world::World;

/// The run/walk key (`CCParty::HandleMessage_ToggleRunWalkMessage` 0x0062EC60): flips the party's run/walk toggle
/// (+0x4A8) and answers that it took the message.
pub fn handle_message_toggle_run_walk_message(world: &mut World) -> bool {
    world.party_state.run = !world.party_state.run;
    true
}

/// The hold key (`CCParty::HandleMessage_ToggleHoldPartyMessage` 0x0062F1F0): sets the party's HoldPositions attribute
/// (+0xA4) to the opposite of its value (its byte +0xC, 0x00838210; the set through the attribute's slot +0x54, whose
/// observers the interface's tree follows, `gui.rs`'s copy into `tree.hold`), and answers that it took the message.
pub fn handle_message_toggle_hold_party_message(world: &mut World) -> bool {
    world.party_state.hold = !world.party_state.hold;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_hold_party_0x0062f1f0_releases_a_held_party() {
        let mut w = World::default();
        w.party_state.hold = true;
        handle_message_toggle_hold_party_message(&mut w);
        assert!(!w.party_state.hold);
    }

    #[test]
    fn toggle_hold_party_0x0062f1f0_holds_a_free_party() {
        let mut w = World::default();
        w.party_state.hold = false;
        handle_message_toggle_hold_party_message(&mut w);
        assert!(w.party_state.hold);
    }

    #[test]
    fn toggle_hold_party_0x0062f1f0_always_takes_the_message() {
        let mut w = World::default();
        w.party_state.hold = false;
        assert!(handle_message_toggle_hold_party_message(&mut w));
        assert!(handle_message_toggle_hold_party_message(&mut w));
        assert!(!w.party_state.hold);
        // The run/walk toggle beside it is untouched.
        let run = w.party_state.run;
        handle_message_toggle_hold_party_message(&mut w);
        assert_eq!(w.party_state.run, run);
    }

    #[test]
    fn toggle_run_walk_0x0062ec60_makes_a_running_party_walk() {
        let mut w = World::default();
        w.party_state.run = true;
        handle_message_toggle_run_walk_message(&mut w);
        assert!(!w.party_state.run);
    }

    #[test]
    fn toggle_run_walk_0x0062ec60_makes_a_walking_party_run() {
        let mut w = World::default();
        w.party_state.run = false;
        handle_message_toggle_run_walk_message(&mut w);
        assert!(w.party_state.run);
    }

    #[test]
    fn toggle_run_walk_0x0062ec60_always_takes_the_message() {
        let mut w = World::default();
        w.party_state.run = true;
        assert!(handle_message_toggle_run_walk_message(&mut w));
        assert!(handle_message_toggle_run_walk_message(&mut w));
        assert!(w.party_state.run);
    }
}
