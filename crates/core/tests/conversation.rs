//! Contracts of the dialogue mode, through core's public API (the exe's address in each name).

use paragon_core::GameMode;
use paragon_core::World;

/// GameModeDialog::Leave 0x006910D0, AddKeptCreature 0x0068F820: the mode is made once (GameModeController::Initialize) and its kept
/// walkers are never cleared, so every conversation's leave answers every walker kept in any earlier one, once each.
#[test]
fn game_mode_dialog_leave_answers_every_walker_ever_kept() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Explore, true);
    w.set_game_mode(GameMode::Dialog, true);
    w.keep_out.around([0.0; 3], [4.0, 2.0, 0.0]);
    // A walker 3 m from the box's edge, walking in, is held and kept (KeepWalkerOutOfConversation 0x007A3B90); held again after its
    // state left 4 it is still one entry.
    assert!(
        w.keep_out
            .keep_walker_out(true, Some(0), 7, [-3.0, 1.0], [1.0, 0.0], 1.5)
    );
    assert!(
        w.keep_out
            .keep_walker_out(true, Some(0), 7, [-3.0, 1.0], [1.0, 0.0], 1.5)
    );
    w.leave_dialogue();
    assert_eq!(w.take_released_walkers(), [7]);
    // A later conversation keeps nobody, and its leave still answers the first one's walker.
    w.set_game_mode(GameMode::Dialog, true);
    w.keep_out.around([0.0; 3], [1.0; 3]);
    w.leave_dialogue();
    assert_eq!(w.take_released_walkers(), [7]);
}
