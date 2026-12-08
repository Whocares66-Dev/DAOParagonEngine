use super::SCRIPT_LOG_CHANNEL;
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

/// GetGameMode over the int 7 in `world`: the stack it leaves.
fn get_game_mode(world: &mut World) -> Vec<Value> {
    let (run, stack) = script_run(world, None, GET_GAME_MODE, &[Value::Int(7)], 0);
    assert!(run);
    stack
}

/// 0x0065E4BD-0x0065E4BE: no argument is popped; one int is pushed over the cell beneath. 0x00640060 reads the
/// current mode's number (+0x5C): GM_EXPLORE in a new world, the mode switched to after.
#[test]
fn get_game_mode_0x0065e490_answers_the_current_mode() {
    let mut world = World::default();
    assert_eq!(
        get_game_mode(&mut world),
        [Value::Int(7), Value::Int(GameMode::Explore as i32)]
    );
    world.ask_and_take(GameMode::Combat, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
    assert_eq!(get_game_mode(&mut world)[1], Value::Int(GameMode::Combat as i32));
}

/// 0x0065E4A0-0x0065E4B1: in GM_FLYCAM the mode the last switch left (the controller's +0x88) is pushed, not 6.
#[test]
fn get_game_mode_0x0065e490_answers_the_mode_flycam_left() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Combat, false);
    world.ask_and_take(GameMode::FlyCam, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::FlyCam);
    assert_eq!(get_game_mode(&mut world)[1], Value::Int(GameMode::Combat as i32));
}

/// 0x0065E4B1: the left mode is pushed as it is, with no second test, so FlyCam after FlyCam answers GM_FLYCAM.
#[test]
fn get_game_mode_0x0065e490_answers_flycam_after_flycam() {
    let mut world = World::default();
    world.ask_and_take(GameMode::FlyCam, false);
    world.ask_and_take(GameMode::FlyCam, true);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::FlyCam);
    assert_eq!(get_game_mode(&mut world)[1], Value::Int(GameMode::FlyCam as i32));
}

/// 0x0064006B: with no current mode object the controller answers GM_INVALID (-1), which is pushed.
#[test]
fn get_game_mode_0x0065e490_answers_invalid_with_no_mode() {
    let mut world = World::default();
    world.game_mode_controller_mut().set_mode_for_test(GameMode::Invalid);
    assert_eq!(get_game_mode(&mut world)[1], Value::Int(-1));
}

/// A script that pushes 7, then `target`, `entry` and `channel` (the channel on top, the first popped), then calls
/// LogTrace: whether the run ended without an error, the stack it leaves and the log lines written.
fn log_trace(channel: Value, entry: Value, target: Value) -> (bool, Vec<Value>, Vec<String>) {
    let cells = [Value::Int(7), target, entry, channel];
    script_run_logged(&mut World::default(), None, LOG_TRACE, &cells, 3)
}

/// 0x006688FA, 0x00668921, 0x0066894C: the int, the string and the object are all popped, and nothing is pushed
/// (0x006689F8): the cell beneath is left alone.
#[test]
fn log_trace_0x006688a0_pops_three_and_pushes_nothing() {
    let (run, stack, log) = log_trace(Value::Int(1), text("hello"), Value::Object(OBJECT_INVALID));
    assert!(run);
    assert_eq!(stack, [Value::Int(7)]);
    assert_eq!(log.len(), 1);
}

/// 0x006689B5: the entry is logged on the Script channel ([`SCRIPT_LOG_CHANNEL`]) whatever channel the script
/// names; the popped int is never read, so every channel gives the same line.
#[test]
fn log_trace_0x006688a0_logs_the_entry_on_the_script_channel_whatever_the_channel() {
    let line = format!("[{SCRIPT_LOG_CHANNEL}] hello");
    for channel in [0, 1, 5, SCRIPT_LOG_CHANNEL, -1] {
        let (_, _, log) = log_trace(Value::Int(channel), text("hello"), Value::Object(OBJECT_INVALID));
        assert_eq!(log, std::slice::from_ref(&line), "channel {channel}");
    }
}

/// 0x0066897C: the target is looked up and the answer dropped, so an object that is there (the hero every new
/// world has, the same id in each) and OBJECT_INVALID give the same line.
#[test]
fn log_trace_0x006688a0_keeps_the_target_out_of_the_line() {
    let hero = World::default().hero();
    assert_ne!(hero, OBJECT_INVALID);
    assert_eq!(World::default().hero(), hero);
    let (run, _, with_hero) = log_trace(Value::Int(2), text("hello"), Value::Object(hero));
    assert!(run);
    let (_, _, without) = log_trace(Value::Int(2), text("hello"), Value::Object(OBJECT_INVALID));
    assert_eq!(with_hero, without);
    assert_eq!(with_hero, [format!("[{SCRIPT_LOG_CHANNEL}] hello")]);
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
        let (run, _, log) = log_trace(channel, entry, target);
        assert!(!run);
        assert!(log.is_empty(), "{log:?}");
    }
}
