//! Tests of the online telemetry and statistics commands.

use super::*;

/// Runs SendOnlineTelemetry(type, category, text) and answers the log, the stack left, and whether the interface is
/// unchanged.
fn send_telemetry(kind: i32, category: i32, text: &str) -> (Vec<String>, Vec<Value>, bool) {
    let mut world = World::default();
    let before = format!("{:?}", world.interface());
    let (log, stack) = run(
        &mut world,
        vec![
            s(text),
            int(category),
            int(kind),
            action(SEND_ONLINE_TELEMETRY, 3),
            Op::Retn,
        ],
    );
    let unchanged = format!("{:?}", world.interface()) == before;
    (log, stack, unchanged)
}

/// SendOnlineTelemetry's handler (0x00652170) calls `ForScript_SendOnlineTelemetry` (0x0047D4D0), which returns at once
/// when the online layer is off (the gates 0x0047D529..0x0047D586: no online service, no session): the interface and
/// the log are unchanged. It changes no game state on any path: its only effects are the send on the service's session
/// (0x0047D73F) and its own call for the rest of a long text (0x0047D76B). A text of 16 or more characters (split at
/// 0x0047D5DA), one of 15, or an empty one changes nothing.
#[test]
fn send_online_telemetry_without_an_online_service_changes_nothing_for_any_text() {
    for (kind, category, text) in [
        (1, 2, "hello"),
        (3, 7, ""),
        (3, 7, "fifteen chars!!"),
        (3, 7, "a text far longer than fifteen characters"),
    ] {
        let (log, stack, unchanged) = send_telemetry(kind, category, text);
        assert!(log.is_empty(), "{text:?}");
        assert!(stack.is_empty(), "{text:?}");
        assert!(unchanged, "{text:?}");
    }
}

/// The script command SendOnlineTelemetry (630, handler 0x00652170) takes its three arguments (the type, the category
/// and the text), pushes nothing, and the script runs on: a value below them stays on the stack.
#[test]
fn send_online_telemetry_takes_three_arguments_and_returns_nothing() {
    let mut world = World::default();
    let (_, stack) = run(
        &mut world,
        vec![
            int(42),
            s("text"),
            int(2),
            int(1),
            action(SEND_ONLINE_TELEMETRY, 3),
            int(43),
            Op::Retn,
        ],
    );
    assert_eq!(stack, [Value::Int(42), Value::Int(43)]);
}

/// Runs UpdateOnlineStatistic(name, type, id, value, text) with a value below its arguments and one pushed after, and
/// answers the stack left and whether the interface and the log are unchanged.
fn update_online_statistic(name: &str, kind: i32, id: i32, value: f32, text: &str) -> (Vec<Value>, bool) {
    let mut world = World::default();
    let before = format!("{:?}", world.interface());
    let (log, stack) = run(
        &mut world,
        vec![
            int(42),
            s(text),
            Op::Const(Value::Float(value)),
            int(id),
            int(kind),
            s(name),
            action(UPDATE_ONLINE_STATISTIC, 5),
            int(43),
            Op::Retn,
        ],
    );
    let unchanged = log.is_empty() && format!("{:?}", world.interface()) == before;
    (stack, unchanged)
}

/// `ForScript_UpdateOnlineStatistic` (0x0047F5F0) does nothing with the online layer off (0x0047F62C: its byte +0xDE is
/// 0, JZ to the epilogue), as without an online service: no state changes, whatever the name's and the text's lengths
/// (the cuts to 64 and 255 characters are behind the gate) or the type.
#[test]
fn update_online_statistic_without_an_online_service_changes_nothing() {
    let long_name = "n".repeat(65);
    let long_text = "t".repeat(256);
    for (name, kind, text) in [
        ("STAT", 1, "text"),
        ("", 0, ""),
        (long_name.as_str(), 2, long_text.as_str()),
        ("STAT", 5, "text"),
    ] {
        let (_, unchanged) = update_online_statistic(name, kind, 7, 1.5, text);
        assert!(unchanged, "{name:?} {kind} {text:?}");
    }
}

/// The script command (handler `ScriptCommand::UPDATESTAT` 0x00651EC0) takes its five arguments (the name, two ints,
/// the float, the text), discards the function's answer (0x00652005, then XOR EAX,EAX at 0x00652028) and pushes
/// nothing: the value below them stays and the script runs on.
#[test]
fn update_online_statistic_takes_five_arguments_and_returns_nothing() {
    let (stack, _) = update_online_statistic("STAT", 1, 7, 1.5, "text");
    assert_eq!(stack, [Value::Int(42), Value::Int(43)]);
}
