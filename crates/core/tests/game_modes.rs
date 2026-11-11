//! The game mode controller's switch: the requests it clears (`GameModeController::SwitchMode` 0x00641D30) and the second take
//! that a request from the base slot is given once the old mode has left.

use paragon_core::{GameMode, World};

/// `switch_mode_clears_the_stack_for_the_pregame_mode`: 0x00641EA7, the mode 8 test, then `ClearRequests` (0x00641700): the
/// requests behind the one taken are dropped at the switch.
#[test]
fn switch_mode_clears_the_stack_for_the_pregame_mode() {
    let mut world = World::default();
    world.set_game_mode(GameMode::Cutscene, true);
    world.set_game_mode(GameMode::Pregame, false);
    world.set_game_mode(GameMode::Movie, false);
    assert_eq!(world.interface.mode_requests.len(), 2);
    world.leave_cutscene();
    assert_eq!(world.interface.game_mode, GameMode::Pregame);
    assert!(world.interface.mode_requests.is_empty());
}

/// `switch_mode_clears_the_stack_for_a_load_but_kind_3`: 0x00641EA0, the loading mode's kind 3 skips `ClearRequests`, any other
/// kind clears.
#[test]
fn switch_mode_clears_the_stack_for_a_load_but_kind_3() {
    for (kind, kept) in [(3, 1), (7, 0)] {
        let mut world = World::default();
        world.set_game_mode(GameMode::Cutscene, true);
        world.set_game_mode(GameMode::Loading, false);
        world.set_game_mode(GameMode::Movie, false);
        world.interface.loading_kind = kind;
        world.leave_cutscene();
        assert_eq!(world.interface.game_mode, GameMode::Loading);
        assert_eq!(world.interface.mode_requests.len(), kept, "kind {kind}");
    }
}

/// `switch_mode_takes_a_second_request_after_the_leave`: 0x00641DE9, a base-slot request with a request put on the stack by
/// the old mode's leave is replaced by it (0x00641DF0 not taken).
#[test]
fn switch_mode_takes_a_second_request_after_the_leave() {
    let mut world = World::default();
    world.set_game_mode(GameMode::Dialog, true);
    world.set_game_mode(GameMode::Explore, false);
    assert!(world.interface.mode_requests.is_empty());
    world.leave_dialogue_with(|w| w.set_game_mode(GameMode::Movie, false));
    assert_eq!(world.interface.game_mode, GameMode::Movie);
}
