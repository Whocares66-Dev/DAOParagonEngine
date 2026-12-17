use super::script_test_support::script_run;
use super::script_test_support::script_run_logged;
use super::script_test_support::text;
use crate::gui::GameMode;
use crate::scripting::commands::names::GET_GAME_DIFFICULTY;
use crate::scripting::commands::names::GET_GAME_MODE;
use crate::scripting::commands::names::GET_LOW_RES_TIMER;
use crate::scripting::commands::names::LOG_TRACE;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::world::World;

/// GetGameDifficulty 0x00654CB0 pops nothing and pushes one int (StackPushInteger at 0x00654CC5): the cell beneath
/// stays where it was. 0x00654CB9: the int is the client options' difficulty (ClientOptions +0x68) as it is held,
/// no value clamped or mapped, and the command succeeds after the push (0x00654CD3).
#[test]
fn get_game_difficulty_0x00654cb0_pushes_the_options_difficulty_unchanged() {
    for difficulty in [0, 1, 2, 3, 7, -1] {
        let mut world = World::default();
        world.interface_mut().game_difficulty = difficulty;
        let answer = script_run(&mut world, None, GET_GAME_DIFFICULTY, &[Value::Int(7)], 0);
        assert_eq!(
            answer,
            (true, vec![Value::Int(7), Value::Int(difficulty)]),
            "difficulty {difficulty}"
        );
    }
}

/// GetLowResTimer over the int 7, run on a world whose real clock reads `us` microseconds and whose world clock
/// reads an hour: whether the run ended without an error, and the stack it leaves.
fn low_res_timer(us: i64) -> (bool, Vec<Value>) {
    let mut world = World::default().with_clock(|c| c.now = 3600.0);
    world.slice_mut().set_clock(move || us);
    script_run(&mut world, None, GET_LOW_RES_TIMER, &[Value::Int(7)], 0)
}

/// When a script calls GetLowResTimer, the script command shall immediately push the real clock's whole
/// milliseconds as a 32-bit count read as an int, popping nothing, whatever the world's clock reads.
/// [GETLOWRESTIMER 0x0064E960: `GetTickCount`, its DWORD pushed by StackPushInteger at 0x0064E96C]
#[test]
fn get_low_res_timer_0x0064e960_pushes_the_real_clock_in_milliseconds() {
    assert_eq!(low_res_timer(2_500_999), (true, vec![Value::Int(7), Value::Int(2500)]));
    // The count is 32 bits: past 2^32 ms it begins again.
    assert_eq!(low_res_timer((0x1_0000_0000 + 5) * 1000).1[1], Value::Int(5));
}

/// GETGAMEMODE 0x0065E490 returns script.ldf's GM_* number. FlyCam (6) reads the previous
/// mode once, including a previous FlyCam on a forced re-entry.
#[test]
fn get_game_mode_reports_the_current_mode_or_the_one_flycam_left() {
    use GameMode::{Combat, Explore, FlyCam};
    let mut world = World::default();
    for (mode, force, expected) in [
        (Explore, false, 0),
        (Combat, false, 1),
        (FlyCam, false, 1),
        (FlyCam, true, 6),
    ] {
        if mode != Explore {
            world.ask_and_take(mode, force);
        }
        assert_eq!(world.game_mode_controller().mode(), mode);
        let answer = script_run(&mut world, None, GET_GAME_MODE, &[Value::Int(7)], 0);
        assert_eq!(
            answer,
            (true, vec![Value::Int(7), Value::Int(expected)]),
            "{mode:?} force={force}"
        );
    }
}

/// 0x0064006B: with no current mode object the controller answers GM_INVALID (-1), which is pushed.
#[test]
fn get_game_mode_0x0065e490_answers_invalid_with_no_mode() {
    let mut world = World::default();
    world.game_mode_controller_mut().set_mode_for_test(GameMode::Invalid);
    let answer = script_run(&mut world, None, GET_GAME_MODE, &[Value::Int(7)], 0);
    assert_eq!(answer, (true, vec![Value::Int(7), Value::Int(-1)]));
}

/// LogTrace 0x006688A0 pops the channel, message and object, and pushes nothing.
/// The log call at 0x006689C7 uses channel 0x14 and the message alone for every target.
#[test]
fn log_trace_writes_the_message_to_the_script_channel() {
    let mut world = World::default();
    for channel in [0, 1, 2, 5, 20, -1] {
        for target in [world.hero(), OBJECT_INVALID] {
            let cells = [Value::Int(7), Value::Object(target), text("hello"), Value::Int(channel)];
            let (run, stack, log) = script_run_logged(&mut world, None, LOG_TRACE, &cells, 3);
            assert!(run);
            assert_eq!(stack, [Value::Int(7)]);
            assert_eq!(log, ["[20] hello"], "channel {channel}, target {target}");
        }
    }
}

/// A pop that fails fails the command, nothing logged: a channel that is not an int (0x00668905, failing at
/// 0x00668910), an entry that is not a string (0x00668928, failing at 0x00668937), a target that is not an object
/// (0x00668953, to 0x00668937).
#[test]
fn log_trace_0x006688a0_fails_where_a_pop_fails_and_logs_nothing() {
    for (channel, entry, target) in [
        (Value::Float(1.0), text("hello"), Value::Object(OBJECT_INVALID)),
        (Value::Int(1), Value::Int(3), Value::Object(OBJECT_INVALID)),
        (Value::Int(1), text("hello"), Value::Int(4)),
    ] {
        let cells = [Value::Int(7), target, entry, channel];
        let (run, _, log) = script_run_logged(&mut World::default(), None, LOG_TRACE, &cells, 3);
        assert!(!run);
        assert!(log.is_empty(), "{log:?}");
    }
}
