use crate::gui::GameMode;
use crate::scripting::commands::gui::tests_support::tests::{run_one_argument, run_one_argument_in, st};
use crate::scripting::commands::names::{PLAY_CUTSCENE, PLAY_MOVIE, SET_GAME_MODE};
use crate::scripting::value::Value;
use crate::scripting::value::Value::Int as I;
use crate::world::World;

/// The commands of one int or one object that push nothing: each pops its argument alone and answers 0, the cell
/// beneath untouched: SetGameMode (`XOR EAX,EAX` at 0x0065E516), PlayCutscene (`StackPopObject`, CALL 0x00A2F6D0 at
/// 0x00651253, takes the one object off the top) and PlayMovie (`XOR EAX,EAX` at 0x0065ED68).
#[test]
fn set_game_mode_play_cutscene_and_play_movie_pop_their_argument_alone() {
    for (command, argument) in [
        (SET_GAME_MODE, I(GameMode::Combat as i32)),
        (PLAY_CUTSCENE, Value::Object(7)),
        (PLAY_MOVIE, Value::Resource("intro".into())),
    ] {
        let (result, stack) = run_one_argument(command, &[I(5), argument]);
        assert!(result.is_ok(), "{command}");
        assert_eq!(stack, [I(5)], "{command}");
    }
}

/// SetGameMode (0x0065E4E0): StackPopInteger (0x0065E4EB) failing returns -639 (0x0065E4F4) before any mode is
/// asked for.
#[test]
fn set_game_mode_0x0065e4e0_fails_the_script_without_an_int() {
    let mut w = World::default();
    for cells in [vec![], vec![Value::Float(1.0)], vec![st("1")]] {
        assert!(
            run_one_argument_in(&mut w, SET_GAME_MODE, &cells).0.is_err(),
            "{cells:?}"
        );
    }
    assert_eq!(w.game_mode_controller().base_request_mode(), GameMode::Explore);
    assert!(w.game_mode_controller().requests().is_empty());
    w.tick(1.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
}

/// `SetGameMode(mode, 0, 0)` (CALL 0x006414A0 at 0x0065E511): filed unforced, with no data, and nothing switched in
/// the call; the controller's next update takes it.
#[test]
fn set_game_mode_0x0065e4e0_files_the_mode_unforced() {
    let mut w = World::default();
    assert!(
        run_one_argument_in(&mut w, SET_GAME_MODE, &[I(GameMode::Combat as i32)])
            .0
            .is_ok()
    );
    assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(
        (
            w.game_mode_controller().base_request_mode(),
            w.game_mode_controller().base_request_force()
        ),
        (GameMode::Combat, false)
    );
    w.tick(1.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Combat);

    let mut w = World::default();
    assert!(
        run_one_argument_in(&mut w, SET_GAME_MODE, &[I(GameMode::PartyPicker as i32)])
            .0
            .is_ok()
    );
    assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
    let request = w.game_mode_controller().requests().front().expect("the request filed");
    assert_eq!((request.mode, request.force), (GameMode::PartyPicker, false));
    assert!(request.data.is_none());
}
