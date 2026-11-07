//! The command-clearing contracts (`CCObject::ClearCurrentCommand` 0x0073C730, through its callers): which command under
//! way a script's or the engine's clear ends, and the COMMAND_COMPLETE (36) the object's script then receives.

mod common;

use common::{call, creature, events, world};
use paragon_core::Value::{Int as I, Object as O};
use paragon_core::{CLEARED, COMMAND_COMPLETE, CommandData, EXECUTE_EFFECT, WAIT, World};

/// A creature with a command of `kind` under way, static or not, and a static and a plain one waiting.
fn busy(kind: i32, is_static: bool) -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    w.add_command(
        c,
        CommandData {
            kind,
            is_static,
            ..CommandData::default()
        },
    );
    w.start_next(c);
    for is_static in [true, false] {
        w.add_command(
            c,
            CommandData {
                kind: WAIT,
                is_static,
                ..CommandData::default()
            },
        );
    }
    events(&mut w);
    (w, c)
}

/// The COMMAND_COMPLETEs queued to `c`: (the command's type, its status).
fn completions(w: &mut World, c: u32) -> Vec<(i32, i32)> {
    events(w)
        .into_iter()
        .filter(|e| e.0 == c && e.1 == COMMAND_COMPLETE)
        .map(|e| (e.3[0], e.3[1]))
        .collect()
}

/// `ClearCurrentCommand` 0x0073C759: the script command ClearCurrentCommand (`ClearCurrentCommand(-2, 0, 1, 0)`, 0x0065BF8A)
/// leaves a static command under way (a death's ExecuteEffect: +0xC is 1, 0x0073C749 and 0x0073C74E) running, and ends any
/// other as cleared (0x0073C776, its a4 of 1), whatever its step.
#[test]
fn clear_current_command_leaves_a_static_command_running() {
    let (mut w, c) = busy(EXECUTE_EFFECT, true);
    call(&mut w, c, 540, &[O(c)]);
    assert!(
        w.get(c)
            .unwrap()
            .current
            .as_ref()
            .is_some_and(|q| q.kind == EXECUTE_EFFECT)
    );
    assert!(completions(&mut w, c).is_empty());
    let (mut w, c) = busy(EXECUTE_EFFECT, false);
    call(&mut w, c, 540, &[O(c)]);
    assert!(w.get(c).unwrap().current.is_none());
    assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
}

/// `ClearCurrentCommand` 0x0073C752: a deactivation (`CCObject::SetActive` 0x00698CD0's `ClearAllCommands(1, 1)`, here
/// SetObjectActive(FALSE) with no animation) ends even a static command under way, with its COMMAND_COMPLETE, while the
/// clear of the queue (0x0073C985) keeps the static command waiting and frees the other.
#[test]
fn clear_current_command_ends_a_static_command_on_deactivation() {
    let (mut w, c) = busy(EXECUTE_EFFECT, true);
    call(&mut w, c, 140, &[O(c), I(0), I(0), I(0)]);
    let o = w.get(c).unwrap();
    assert!(!o.active);
    assert!(o.current.is_none());
    assert_eq!(o.commands.iter().map(|q| q.is_static).collect::<Vec<_>>(), [true]);
    assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
}

/// `ClearCurrentCommand` with nothing under way does nothing (0x0073C73D); a soft clear (ClearAllCommands(object, FALSE),
/// a4 0) ends a command under way only where its front sub-action gives way, its byte +4 0 (0x0073C77A, 0x0073C77F: a wait,
/// a move), or where it has none left (0x0073C76D, a finished command); a command whose step does not give way (an
/// ExecuteEffect's) keeps running.
#[test]
fn clear_current_command_a_soft_clear_ends_only_a_step_that_gives_way() {
    let (mut w, area) = world();
    let idle = creature(&mut w, area, 0, [0.0; 3]);
    call(&mut w, idle, 540, &[O(idle)]);
    assert!(completions(&mut w, idle).is_empty());
    for (kind, ends) in [(WAIT, true), (EXECUTE_EFFECT, false)] {
        let (mut w, c) = busy(kind, false);
        call(&mut w, c, 538, &[O(c), I(0)]);
        assert_eq!(w.get(c).unwrap().current.is_none(), ends, "{kind}");
        assert_eq!(completions(&mut w, c).len(), usize::from(ends), "{kind}");
    }
}

/// The script command ClearAllCommands (538, `ScriptCommand::CLEARALLCOMMANDS` 0x0065BDE0): the clear is hard only where the
/// int is exactly 1 (0x0065BE3E `CMP [ESP+0x8], 0x1; SETZ CL`), so a 2 is a soft clear and leaves a step that does not give
/// way running; it answers 1 for any object that exists, whatever it cleared (0x0065BE50), and 0 for none (0x0065BE3C).
#[test]
fn clear_all_commands_is_hard_only_for_1_and_answers_whether_the_object_exists() {
    let (mut w, c) = busy(EXECUTE_EFFECT, false);
    assert_eq!(call(&mut w, c, 538, &[O(c), I(2)]), [I(1)]);
    assert!(w.get(c).unwrap().current.is_some());
    assert_eq!(call(&mut w, c, 538, &[O(c), I(1)]), [I(1)]);
    assert!(w.get(c).unwrap().current.is_none());
    assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
    assert_eq!(call(&mut w, c, 538, &[O(c), I(1)]), [I(1)], "nothing left to clear");
    assert_eq!(call(&mut w, c, 538, &[O(paragon_core::OBJECT_INVALID), I(1)]), [I(0)]);
}
