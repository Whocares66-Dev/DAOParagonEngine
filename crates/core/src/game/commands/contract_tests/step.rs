//! The command chain's requirements: the owner's step (`CCObject::StepCommands` 0x0073D320: a finished command ended at
//! its head, the queue's head started, the list run), the runner over the sub-actions (`RunCurrentCommand` 0x0073CB60),
//! a command's end (`CSCommandHandler::End` 0x00742190: the type's end handler, then `Commands::EndShared` 0x00746900)
//! and the COMMAND_COMPLETE the owner's script is given (`Commands::SendCommandComplete` 0x00743DD0).

use super::*;
use crate::ai::movement::{disable_controller_collision, set_controller_interaction_count};
use crate::animation::sync_align::REVERSE_RATE;
use crate::game::carry_out::SubActionList;
use crate::game::carry_out::sub_actions::{Answer, DrawOn, Entry, Runs, SubAction, run_current_command, started};
use crate::game::cast::use_ability::{Casting, UseAbility};
use crate::game::combat::CastRecord;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::attack::{FAILED, TARGET_DESTROYED};
use crate::game::commands::{
    DEATHBLOW, DRIVE, EXECUTE_EFFECT, FLY, JUMP_TO_OBJECT, MOVE_TO_POINTS, PATH_ACTION_REQUIRED, START_REFUSED_END,
    UNEQUIP_ITEM, USE_OBJECT,
};
use crate::game::effects::EffectData;
use crate::game::effects::animation::{EFFECT_KNOCKDOWN, PARALYZE_PRIORITY, TYPE_PARALYZE};
use crate::scripting::commands::names::{COMMAND_UNEQUIP_ITEM, GET_OBJECT_ACTIVE};
use crate::scripting::events::{Queued, end_finished_command};
use crate::test_support::call;

/// A result no end gives but a failure: the step ends the command with it at once.
const FAILURE: i32 = -3;

/// The results an end can carry: an arrival, a failure, a clear.
const RESULTS: [i32; 3] = [SUCCESSFUL, FAILED, CLEARED];

/// A world with an area and a living creature in it, for the ends driven at the world's end call.
fn owner() -> (World, u32, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    (w, area, c)
}

fn placeable(w: &mut World, area: u32) -> u32 {
    w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO)
}

/// A command of `kind` with nothing in its bag.
fn of(kind: i32) -> CommandData {
    CommandData {
        kind,
        ..CommandData::default()
    }
}

/// A wait of `seconds`, its float telling it apart from the others queued.
fn wait_of(seconds: f32) -> CommandData {
    CommandData {
        kind: WAIT,
        floats: vec![seconds],
        ..CommandData::default()
    }
}

/// The COMMAND_COMPLETEs given to `o` since the last look, delivered now or queued: (type, result).
fn completes(w: &mut World, o: u32) -> Vec<(i32, i32)> {
    std::iter::from_fn(|| w.next_given_to())
        .filter(|(to, q)| *to == o && q.event.kind == COMMAND_COMPLETE)
        .map(|(_, q)| (q.event.data.ints()[0], q.event.data.ints()[1]))
        .collect()
}

/// The one COMMAND_COMPLETE given since the last look.
fn the_complete(w: &mut World) -> EventData {
    let mut all: Vec<Queued> = std::iter::from_fn(|| w.next_given())
        .filter(|q| q.event.kind == COMMAND_COMPLETE)
        .collect();
    assert_eq!(all.len(), 1, "one COMMAND_COMPLETE");
    all.remove(0).event
}

/// `o` running `command`, ended in its step with `result` (the step's failure, `ClearCurrentCommand(result, 1, 1, 0)`
/// at 0x0073D436).
fn failed(w: &mut World, o: u32, command: CommandData, result: i32) {
    w.add_command(o, command);
    w.start_next(o, &crate::game::NoTables);
    w.complete(&crate::game::NoTables, o, result);
}

/// The command `o`'s GetPreviousCommand answers: its type and its ints, (0, []) for none.
fn previous_of(w: &mut World, o: u32) -> (i32, Vec<i32>) {
    match &call(w, o, crate::scripting::commands::names::GET_PREVIOUS_COMMAND, &[O(o)])[..] {
        [Value::Engine(crate::scripting::value::Engine { data: id, .. })] => match id.as_deref() {
            Some(crate::world::state::engine_structures::EngineData::Command(c)) => (c.kind, c.ints.clone()),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// Whether a script's GetObjectActive answers true for `o`.
fn active(s: &mut Stage, o: u32) -> bool {
    s.cmd(o, GET_OBJECT_ACTIVE, &[O(o)]) == [I(1)]
}

// The owner's step: what starts and when.

/// When a script queues a command on an idle owner, the owner's step shall make it the current command at the next
/// update and not before. [QueueCommand 0x0073CD10, StepCommands 0x0073D320, StartNextCommand 0x0073C7D0]
#[test]
fn a_command_queued_on_an_idle_owner_is_current_from_its_next_step() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    assert_eq!(
        (s.current(c), s.waiting(c)),
        (0, vec![WAIT]),
        "not current in the queueing call"
    );
    assert_eq!(crate::game::commands::current_command_type(&s.w, c), 0);
    s.frame(FRAME_MS);
    assert_eq!((s.current(c), s.waiting(c)), (WAIT, vec![]), "current at the next step");
    assert_eq!(crate::game::commands::current_command_type(&s.w, c), WAIT);
}

/// When the owner's step starts a command whose type has no start handler (the invalid type 0, or 0x22 or 0x23), the
/// owner's step shall immediately drop it: it is not made current, no COMMAND_COMPLETE is ever sent for it, and the
/// command behind it starts at the next step. [CSCommandHandler::Start 0x00742DA0: the null test of the start table's
/// slot at 0x00742DBD, before the command is filed at 0x00742DCD; StartNextCommand 0x0073C7D0's PopFront]
#[test]
fn a_command_of_a_type_with_no_start_handler_is_dropped_at_its_start() {
    for kind in [0, 0x22, 0x23] {
        let (mut s, c) = alone();
        s.w.add_command(
            c,
            CommandData {
                kind,
                ..CommandData::default()
            },
        );
        let wait = s.wait(c, 5.0);
        s.give(c, &wait);
        s.frame(FRAME_MS);
        assert_eq!(
            (s.current(c), s.waiting(c)),
            (0, vec![WAIT]),
            "type {kind}: popped, not current"
        );
        s.frame(FRAME_MS);
        assert_eq!(
            (s.current(c), s.waiting(c)),
            (WAIT, vec![]),
            "type {kind}: the next starts"
        );
        assert!(completes(&mut s.w, c).is_empty(), "type {kind}: no COMMAND_COMPLETE");
    }
}

/// When the owner's step finds no command under way, the owner's step shall immediately start the queue's head alone,
/// the others left waiting in their order. [StepCommands 0x0073D38B, StartNextCommand 0x0073C7D0: one PopFront at
/// 0x0073C7E2, and nothing with the count +0x2D4 at 0, 0x0073C7D3]
#[test]
fn the_step_starts_the_queues_head_alone() {
    // (case, commands queued, the one started, the types left waiting)
    type Case = (&'static str, &'static [i32], i32, &'static [i32]);
    const CASES: [Case; 3] = [
        ("nothing queued starts nothing", &[], 0, &[]),
        ("one queued starts", &[WAIT], WAIT, &[]),
        (
            "the head starts and the rest wait in order",
            &[WAIT, TURN, PLAY_ANIMATION],
            WAIT,
            &[TURN, PLAY_ANIMATION],
        ),
    ];
    for (case, queued, current, left) in CASES {
        let (mut s, c) = alone();
        for &kind in queued {
            let command = match kind {
                WAIT => s.wait(c, 5.0),
                TURN => s.cmd(c, COMMAND_TURN, &[F(30.0)]).remove(0),
                _ => s.cmd(c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0),
            };
            s.give(c, &command);
        }
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), current, "{case}");
        assert_eq!(s.waiting(c), left, "{case}");
        assert!(s.completes(c).is_empty(), "{case}: no command ends");
    }
    // The second queued starts once the head has ended, and only it.
    let (mut w, _, c) = owner();
    for seconds in [1.0, 2.0, 3.0] {
        w.add_command(c, wait_of(seconds));
    }
    w.start_next(c, &crate::game::NoTables);
    w.complete(&crate::game::NoTables, c, SUCCESSFUL);
    w.advance_step(&crate::game::NoTables);
    assert_eq!(
        w.start_next(c, &crate::game::NoTables).map(|q| q.floats.clone()),
        Some(vec![2.0])
    );
    let left: Vec<f32> = w.orders(c).unwrap().commands.iter().map(|q| q.floats[0]).collect();
    assert_eq!(left, [3.0], "the rest still waiting in order");
}

/// Whenever the owner is inactive, the owner's step shall never start, run or end a command.
/// [StepCommands 0x0073D320: the active byte +0x2C5 at 0x0073D34D; CCCreature::Update 0x006BE4B0 at 0x006BE4D9]
#[test]
fn an_inactive_owner_starts_runs_and_ends_nothing() {
    // Nothing starts, and a finished command is not ended.
    let (mut s, c) = alone();
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.w.activity_mut(c).unwrap().active = false;
    s.frames(3);
    assert_eq!((s.current(c), s.waiting(c)), (0, vec![WAIT]), "nothing starts");
    s.w.activity_mut(c).unwrap().active = true;
    s.frames(3);
    assert_eq!(s.current(c), WAIT);
    assert!(s.w.finished(c), "run out, waiting for the next step's head");
    s.w.activity_mut(c).unwrap().active = false;
    s.frames(3);
    assert_eq!(s.current(c), WAIT, "nothing ends");
    assert!(s.completes(c).is_empty());
    s.w.activity_mut(c).unwrap().active = true;
    s.frame(FRAME_MS);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)]);
    // Nothing is run: a wait under way is not counted while its owner is inactive.
    let (mut s, c) = alone();
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.frame(FRAME_MS);
    s.w.activity_mut(c).unwrap().active = false;
    s.frames(5);
    assert!(!s.w.finished(c), "the wait is not run");
    s.w.activity_mut(c).unwrap().active = true;
    s.frames(3);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)], "it runs and ends once active");
}

/// Whenever a creature takes part in the dialogue under way, the owner's step shall never start or end its commands.
/// [CCCreature::Update 0x006BE4B0: IsParticipant at 0x006BE500, the return at 0x006BE515]
#[test]
fn a_dialogues_participant_starts_and_ends_nothing() {
    // (case, whether the first wait is under way when the dialogue begins: its end, else its start, is held)
    const CASES: [(&str, bool); 2] = [
        ("a queued command is not started", false),
        ("a finished command is not ended", true),
    ];
    for (case, under_way) in CASES {
        let (mut s, c) = alone();
        let (first, second) = (s.wait(c, 0.1), s.wait(c, 5.0));
        s.give(c, &first);
        s.give(c, &second);
        if under_way {
            s.frames(3);
            assert!(s.w.finished(c), "{case}: run out");
        }
        s.w.insert_frozen(c);
        s.frames(5);
        let expected = if under_way {
            (WAIT, vec![WAIT])
        } else {
            (0, vec![WAIT, WAIT])
        };
        assert_eq!((s.current(c), s.waiting(c)), expected, "{case}");
        assert!(s.completes(c).is_empty(), "{case}: nothing ends");
    }
}

/// After a dialogue a creature took part in, the owner's step shall tell its first step the whole time the dialogue
/// took. [CCCreature::Update 0x006BE4B0: the timer's step at 0x006BE58D is behind the participant's return at
/// 0x006BE515]
#[test]
fn a_dialogues_participant_is_told_the_whole_time_after() {
    let (mut s, c) = alone();
    let (first, second) = (s.wait(c, 0.3), s.wait(c, 5.0));
    s.give(c, &first);
    s.give(c, &second);
    s.frame(100.0);
    assert_eq!(s.current(c), WAIT);
    s.w.insert_frozen(c);
    s.frames(5);
    s.w.remove_frozen(c);
    // The first step after is told 600 ms, past the wait's 300: its last sub-action answers 1 in it.
    s.frame(100.0);
    assert!(s.w.finished(c), "the whole time counted in one step");
    assert!(s.completes(c).is_empty(), "ended only at the next head");
    s.frame(100.0);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)]);
}

/// When a command whose start adds no sub-action is started, the owner's step shall end it with result 1 at the next
/// update, the command current until then. [StepCommands 0x0073D360: ClearCurrentCommand(1, 1, 1, 0); the stub start
/// 0x007421D0; MoveToObjectStart 0x00746F00; MoveToLocationStart 0x00745630 and ExecuteEffectStart 0x00742B70 for an
/// owner that is no creature]
#[test]
fn a_start_that_adds_no_sub_action_ends_with_success_at_the_next_step() {
    // (case, how the owner and its command are made: the owner and the type)
    type Make = fn(&mut Stage) -> (u32, i32);
    fn walk_to_gone(s: &mut Stage) -> (u32, i32) {
        let c = s.creature(Vec3::ZERO);
        let gone = s.creature(Vec3::new(5.0, 0.0, 0.0));
        let walk = s
            .cmd(c, COMMAND_MOVE_TO_OBJECT, &[O(gone), I(1), F(1.0), I(0), F(3.0)])
            .remove(0);
        s.w.destroy(gone);
        s.give(c, &walk);
        (c, MOVE_TO_OBJECT)
    }
    fn equip(s: &mut Stage) -> (u32, i32) {
        let c = s.creature(Vec3::ZERO);
        let item = s.w.add(ObjectType::Item, "i", "i", s.w.module(), Vec3::ZERO);
        let equip = s.cmd(c, COMMAND_EQUIP_ITEM, &[O(item), I(0), I(-1)]).remove(0);
        s.give(c, &equip);
        (c, EQUIP_ITEM)
    }
    fn unequip(s: &mut Stage) -> (u32, i32) {
        let c = s.creature(Vec3::ZERO);
        let item = s.w.add(ObjectType::Item, "i", "i", s.w.module(), Vec3::ZERO);
        let unequip = s.cmd(c, COMMAND_UNEQUIP_ITEM, &[O(item)]).remove(0);
        s.give(c, &unequip);
        (c, UNEQUIP_ITEM)
    }
    fn object(s: &mut Stage, kind: ObjectType, command: CommandData) -> u32 {
        let o = s.w.add(kind, "o", "o", s.area, Vec3::ZERO);
        s.w.activity_mut(o).unwrap().active = true;
        s.w.add_command(o, command);
        o
    }
    fn placeables_move(s: &mut Stage) -> (u32, i32) {
        let chest = s.w.add(ObjectType::Placeable, "chest", "chest", s.area, Vec3::ZERO);
        s.w.activity_mut(chest).unwrap().active = true;
        let here = crate::test_support::location_cell();
        let walk = s.cmd(chest, COMMAND_MOVE_TO_LOCATION, &[here, I(1), I(0)]).remove(0);
        s.give(chest, &walk);
        (chest, MOVE_TO_LOCATION)
    }
    fn placeables_effect(s: &mut Stage) -> (u32, i32) {
        (object(s, ObjectType::Placeable, of(EXECUTE_EFFECT)), EXECUTE_EFFECT)
    }
    const CASES: [(&str, Make); 5] = [
        ("a move to an object that is gone", walk_to_gone),
        ("an equip, whose start is the stub", equip),
        ("an unequip, whose start is the stub", unequip),
        ("a placeable's move to a location", placeables_move),
        ("a placeable's ExecuteEffect", placeables_effect),
    ];
    assert_eq!(
        START_REFUSED_END, SUCCESSFUL,
        "a start's refusal is the empty list's success"
    );
    for (case, make) in CASES {
        let mut s = Stage::new();
        let (o, kind) = make(&mut s);
        s.frame(FRAME_MS);
        assert_eq!(s.current(o), kind, "{case}: current for one step");
        assert!(s.completes(o).is_empty(), "{case}: nothing ends in the starting step");
        s.frame(FRAME_MS);
        assert_eq!((s.current(o), s.previous(o)), (0, kind), "{case}");
        assert_eq!(s.completes(o), [(kind, SUCCESSFUL)], "{case}");
    }
    // An equip leaves the item where it was.
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    let item = s.w.add(ObjectType::Item, "i", "i", s.w.module(), Vec3::ZERO);
    let equip = s.cmd(c, COMMAND_EQUIP_ITEM, &[O(item), I(0), I(-1)]).remove(0);
    s.give(c, &equip);
    s.frames(2);
    assert!(s.w.holdings(c).unwrap().equipped.is_empty(), "nothing equipped");
    assert_eq!(s.w.place(item).unwrap().area, s.w.module(), "the item where it was");
    // A placeable's or a trigger's finished wait ends at its next step as a creature's does (CCPlaceable::Update
    // 0x0074DA40, CCTrigger::Update 0x00798DB0).
    for kind in [ObjectType::Placeable, ObjectType::Trigger] {
        let (mut w, area, _) = owner();
        let t = w.add(kind, "t", "t", area, Vec3::ZERO);
        w.add_command(t, wait_of(1.0));
        w.start_next(t, &crate::game::NoTables);
        w.complete(&crate::game::NoTables, t, SUCCESSFUL);
        assert!(
            w.finished(t) && completes(&mut w, t).is_empty(),
            "{kind:?}: not in the step that finished it"
        );
        w.advance_step(&crate::game::NoTables);
        assert_eq!(completes(&mut w, t), [(WAIT, SUCCESSFUL)], "{kind:?}'s wait");
    }
    // A command loaded with an empty list ends alike at the first step after the load.
    let (mut w, _, c) = owner();
    w.restore_commands(c, Some(wait_of(1.0)), Vec::new(), Some(Vec::new()));
    let _ = completes(&mut w, c);
    w.advance_step(&crate::game::NoTables);
    assert_eq!(
        completes(&mut w, c),
        [(WAIT, SUCCESSFUL)],
        "a loaded command with no sub-action"
    );
}

/// When an ExecuteEffect starts on a creature, the owner's step shall immediately put its effect pose under way, the
/// command not finished by its start. [ExecuteEffectStart 0x00742B70: AddSubAction(0x33) at 0x00742BF4]
#[test]
fn an_execute_effect_on_a_creature_is_under_way_from_its_start() {
    let (mut w, _, c) = owner();
    w.add_command(c, of(EXECUTE_EFFECT));
    w.start_next(c, &crate::game::NoTables);
    assert!(!w.finished(c), "not finished at its start");
    assert_eq!(w.under_way(c).map(|q| q.kind), Some(EXECUTE_EFFECT));
    assert!(
        crate::game::effects::animation::executing_effect(&w, c),
        "the pose under way"
    );
    // An owner that is no creature has none: the effect is not executed.
    let (mut w, area, _) = owner();
    let p = placeable(&mut w, area);
    w.add_command(p, of(EXECUTE_EFFECT));
    w.start_next(p, &crate::game::NoTables);
    assert!(w.finished(p) && !crate::game::effects::animation::executing_effect(&w, p));
}

// Finishing and failing.

/// When a command's last sub-action answers 1 in a step, the owner's step shall end it with result 1 at the next
/// update, before it starts the queue's next command. [RunCurrentCommand 0x0073CB60 never ends it; StepCommands
/// 0x0073D360 ClearCurrentCommand(1, 1, 1, 0), then StartNextCommand 0x0073D38B]
#[test]
fn a_finished_command_ends_with_success_at_the_head_of_the_next_step() {
    // (case, whether the wait is static)
    const CASES: [(&str, bool); 2] = [("a plain wait", false), ("a static wait, ended by the head too", true)];
    for (case, is_static) in CASES {
        let (mut s, c) = alone();
        let (first, second) = (s.wait(c, 0.1), s.wait(c, 5.0));
        s.add(c, &first, 0, i32::from(is_static), 0);
        s.give(c, &second);
        s.frame(100.0);
        assert!(!s.w.finished(c), "{case}: the starting step counts none of the wait");
        s.frame(100.0);
        assert_eq!(s.current(c), WAIT, "{case}: run out and still current");
        assert!(s.w.finished(c), "{case}");
        assert_eq!(s.waiting(c), [WAIT], "{case}: nothing begun behind it");
        assert!(
            s.completes(c).is_empty(),
            "{case}: nothing ends in the step that finished it"
        );
        s.frame(100.0);
        assert_eq!(s.previous(c), WAIT, "{case}");
        assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)], "{case}");
        assert_eq!(
            (s.current(c), s.waiting(c)),
            (WAIT, vec![]),
            "{case}: the next started in the same step"
        );
    }
}

/// If a clear comes between the step that finished a command and the next step, then the clear shall immediately end
/// it with -2 instead of 1, and it shall end once. [ClearCurrentCommand 0x0073C730: an empty list at 0x0073C76D]
#[test]
fn a_clear_before_the_next_step_ends_a_finished_command_as_cleared() {
    // (case, whether the clear is hard)
    const CASES: [(&str, bool); 2] = [("a soft clear", false), ("a hard clear", true)];
    for (case, hard) in CASES {
        let (mut s, c) = alone();
        let wait = s.wait(c, 0.1);
        s.give(c, &wait);
        s.frame(100.0);
        s.frame(100.0);
        assert!(s.w.finished(c), "{case}");
        s.clear(c, hard);
        assert_eq!((s.current(c), s.previous(c)), (0, WAIT), "{case}");
        s.frames(2);
        assert_eq!(s.completes(c), [(WAIT, CLEARED)], "{case}: once, as cleared");
    }
    // A scripted animation, which does not give way to a soft clear while it plays, gives way once finished.
    for hard in [1, 0] {
        let (mut w, _, c) = owner();
        let play = call(&mut w, c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
        call(&mut w, c, ADD_COMMAND, &[O(c), play, I(0), I(0), I(0)]);
        w.start_next(c, &crate::game::NoTables);
        w.complete(&crate::game::NoTables, c, SUCCESSFUL);
        call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(hard)]);
        w.advance_step(&crate::game::NoTables);
        assert_eq!(
            completes(&mut w, c),
            [(PLAY_ANIMATION, CLEARED)],
            "a finished animation, hard {hard}"
        );
    }
}

/// When a sub-action answers a failure, the owner's step shall immediately end the command in that step with the
/// answer as its result, static or not. [StepCommands 0x0073D3C3..0x0073D436: ClearCurrentCommand(answer, 1, 1, 0)]
#[test]
fn a_failing_sub_action_ends_its_command_in_that_step_with_its_answer() {
    // An attack's approach finding its target gone (ApproachMelee 0x007AA560, -7).
    let (mut s, c, target) = duel();
    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
    s.give(c, &attack);
    s.frames(2);
    assert_eq!(s.current(c), ATTACK);
    s.w.destroy(target);
    s.frame(FRAME_MS);
    assert_eq!(
        (s.current(c), s.previous(c)),
        (0, ATTACK),
        "ended in the step that failed"
    );
    assert_eq!(s.completes(c), [(ATTACK, TARGET_DESTROYED)]);
    // (case, whether static, the failure)
    const CASES: [(&str, bool, i32); 3] = [
        ("a plain wait", false, FAILED),
        ("a static wait", true, FAILED),
        ("another failure", false, -4),
    ];
    for (case, is_static, failure) in CASES {
        let (mut w, _, c) = owner();
        failed(
            &mut w,
            c,
            CommandData {
                is_static,
                ..wait_of(1.0)
            },
            failure,
        );
        assert!(
            w.orders(c).unwrap().current.is_none() && !w.finished(c),
            "{case}: no longer current"
        );
        assert_eq!(completes(&mut w, c), [(WAIT, failure)], "{case}");
    }
}

/// If the owner of a wait is dead, then the wait shall answer -1 at its first call, so the owner's step ends it with -1
/// in the step that starts it. [Wait 0x007A20C0; neither StepCommands 0x0073D320 nor CCCreature::Update 0x006BE4B0
/// asks the owner's death]
#[test]
fn a_dead_owners_wait_fails_with_minus_one_at_its_first_step() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    set_health(&mut s.w, c, 0.0);
    s.frame(FRAME_MS);
    assert_eq!((s.current(c), s.previous(c)), (0, WAIT));
    assert_eq!(s.completes(c), [(WAIT, FAILED)]);
}

// The runner.

/// A runner's side that answers each run from a list: the sub-actions it ran with their time spent as each ran, and
/// what the run does besides answering.
struct Scripted {
    world: World,
    object: u32,
    answers: Vec<Answer>,
    ran: Vec<(u32, i32)>,
    during: Option<During>,
}

/// What a run does to the command besides answering.
#[derive(Clone, Copy)]
enum During {
    /// A script's hard clear ends the command.
    Clear,
    /// The command's carrier tells its success ([`World::complete`]).
    CarrierDone,
}

impl Runs for Scripted {
    fn world(&mut self) -> &mut World {
        &mut self.world
    }

    fn run(&mut self, entry: &mut Entry) -> Answer {
        self.ran.push((entry.action.number(), entry.spent_ms));
        match self.during.take() {
            Some(During::Clear) => {
                self.world
                    .clear_current_command(&crate::game::NoTables, self.object, true, false);
            }
            Some(During::CarrierDone) => self.world.complete(&crate::game::NoTables, self.object, SUCCESSFUL),
            None => {}
        }
        if self.answers.is_empty() {
            Answer::GoingOn
        } else {
            self.answers.remove(0)
        }
    }
}

/// An owner with a command under way whose list is `entries`, its handlers answering `answers` in turn.
fn scripted(entries: Vec<Entry>, answers: Vec<Answer>) -> Scripted {
    let mut world = World::default();
    let object = world.hero();
    let o = world.orders_mut(object).expect("the hero");
    o.current = Some(CommandData {
        id: 1,
        kind: WAIT,
        ..CommandData::default()
    });
    o.sub_actions = SubActionList::of(entries);
    Scripted {
        world,
        object,
        answers,
        ran: Vec::new(),
        during: None,
    }
}

/// A wait of `ms` with that length already taken (0: untimed, its first run not yet made).
fn wait_step(ms: i32, length_ms: i32) -> Entry {
    Entry {
        length_ms,
        ..Entry::new(SubAction::Wait { ms }, false)
    }
}

/// A draw or sheathe as a Sheathing's start adds it.
fn draw_step() -> Entry {
    Entry::new(
        SubAction::DrawOrSheathe {
            begun: false,
            on: DrawOn::Command,
        },
        true,
    )
}

/// A wait of 500 ms, taken, with `spent_ms` of it spent.
fn nearly_out(spent_ms: i32) -> Entry {
    Entry {
        spent_ms,
        ..wait_step(500, 500)
    }
}

/// The types of the sub-actions left on the owner's list.
fn left(s: &Scripted) -> Vec<u32> {
    s.world
        .orders(s.object)
        .expect("the hero")
        .sub_actions
        .entries()
        .iter()
        .map(|e| e.action.number())
        .collect()
}

/// When the owner's step runs its command, the runner shall call its sub-actions from the list's front in this order,
/// each with the step's time left, until one answers 0 or fails or the time is used. [RunCurrentCommand 0x0073CB60: CMP
/// EBP, EDX / JNC at 0x0073CBEC]
#[test]
fn the_runner_calls_the_lists_front_for_the_steps_time() {
    /// (case, the list, the handlers' answers, the step's ms, what ran (type, time spent), the types left, the answer)
    struct Case(
        &'static str,
        Vec<Entry>,
        Vec<Answer>,
        i32,
        Vec<(u32, i32)>,
        Vec<u32>,
        Answer,
    );
    use Answer::{Done, Failed, GoingOn};
    let cases = [
        Case(
            "a step of no time runs nothing",
            vec![wait_step(0, 0), draw_step()],
            vec![Done, Done],
            0,
            vec![],
            vec![36, 48],
            Done,
        ),
        Case(
            "one going on stays and nothing behind it runs",
            vec![wait_step(500, 500), draw_step()],
            vec![GoingOn],
            100,
            vec![(36, 100)],
            vec![36, 48],
            GoingOn,
        ),
        Case(
            "an untimed one has no time counted",
            vec![wait_step(500, 0)],
            vec![GoingOn],
            100,
            vec![(36, 0)],
            vec![36],
            GoingOn,
        ),
        Case(
            "a timed one is counted never past its length",
            vec![nearly_out(450)],
            vec![GoingOn],
            100,
            vec![(36, 500)],
            vec![36],
            GoingOn,
        ),
        Case(
            "a done one leaves, the next runs with the time it left",
            vec![nearly_out(450), draw_step()],
            vec![Done, GoingOn],
            100,
            vec![(36, 500), (48, 0)],
            vec![48],
            GoingOn,
        ),
        Case(
            "a done one that took the whole step leaves the next",
            vec![nearly_out(400), draw_step()],
            vec![Done, GoingOn],
            100,
            vec![(36, 500)],
            vec![48],
            Done,
        ),
        Case(
            "the last one done empties the list",
            vec![wait_step(0, 0)],
            vec![Done],
            100,
            vec![(36, 0)],
            vec![],
            Done,
        ),
        Case(
            "a failure is answered at once",
            vec![wait_step(0, 0), draw_step()],
            vec![Failed(-1)],
            100,
            vec![(36, 0)],
            vec![48],
            Failed(-1),
        ),
        Case("an empty list answers done", vec![], vec![], 100, vec![], vec![], Done),
    ];
    for Case(name, list, answers, step_ms, ran, left_after, answer) in cases {
        let mut s = scripted(list, answers);
        let object = s.object;
        assert_eq!(run_current_command(&mut s, object, step_ms), answer, "{name}");
        assert_eq!(s.ran, ran, "{name}");
        assert_eq!(left(&s), left_after, "{name}");
    }
}

/// If a command is cleared while one of its sub-actions runs, then the runner shall immediately stop, the command ended
/// once by the clear, and call nothing more of its list. [RunCurrentCommand 0x0073CB60 at 0x0073CC4B..0x0073CC5A;
/// ReleaseSubActions 0x00745B10]
#[test]
fn a_command_cleared_under_a_run_ends_once_and_the_runner_stops() {
    let mut s = scripted(vec![wait_step(500, 500), draw_step()], vec![Answer::GoingOn]);
    s.during = Some(During::Clear);
    let object = s.object;
    let _ = completes(&mut s.world, object);
    run_current_command(&mut s, object, 100);
    assert_eq!(s.ran.len(), 1, "nothing more of the list called");
    let o = s.world.orders(object).expect("the hero");
    assert!(o.current.is_none() && o.sub_actions.is_empty());
    assert_eq!(o.previous.as_ref().map(|c| c.id), Some(1));
    assert_eq!(
        completes(&mut s.world, object),
        [(WAIT, CLEARED)],
        "ended once, as cleared"
    );
    // A carrier's success under the run lets the list go: the command is done, its owner's next step ending it.
    let mut s = scripted(vec![wait_step(500, 500), draw_step()], vec![Answer::GoingOn]);
    s.during = Some(During::CarrierDone);
    assert_eq!(run_current_command(&mut s, object, 100), Answer::Done);
    assert!(s.world.finished(object), "current with an empty list");
}

/// When a soft clear asks whether the command gives way, the sub-action list shall answer yes for an empty list, else
/// by the byte of the sub-action running now, else by the front's. [ClearCurrentCommand 0x0073C730 at
/// 0x0073C76D..0x0073C77F; CurrentActionQueue +8]
#[test]
fn a_soft_clear_reads_the_running_sub_action_or_else_the_front() {
    let mut running = SubActionList::of(vec![draw_step(), wait_step(0, 0)]);
    assert!(
        running.take_front().is_some_and(|e| e.uninterruptible),
        "the draw is running"
    );
    let cases = [
        ("an empty list gives way", SubActionList::default(), true),
        (
            "a front that gives way",
            SubActionList::of(vec![wait_step(0, 0), draw_step()]),
            true,
        ),
        (
            "a front that does not",
            SubActionList::of(vec![draw_step(), wait_step(0, 0)]),
            false,
        ),
        ("a running one that does not, one that does behind it", running, false),
    ];
    for (name, list, gives_way) in cases {
        assert_eq!(list.front_gives_way(), gives_way, "{name}");
    } // An ExecuteEffect's pose gives way: the effect ends as cleared; a static one is no candidate of the soft clear.
    for is_static in [false, true] {
        let (mut w, _, c) = owner();
        w.add_command(
            c,
            CommandData {
                is_static,
                ..of(EXECUTE_EFFECT)
            },
        );
        w.start_next(c, &crate::game::NoTables);
        let _ = completes(&mut w, c);
        assert_eq!(
            w.clear_current_command(&crate::game::NoTables, c, false, false),
            !is_static,
            "static {is_static}"
        );
        let expected: &[(i32, i32)] = if is_static { &[] } else { &[(EXECUTE_EFFECT, CLEARED)] };
        assert_eq!(completes(&mut w, c), expected, "static {is_static}");
    }
}

/// When a command starts, the command handler shall immediately put its type's start's sub-actions on the list in
/// order, each with its uninterruptible byte. [CSCommandHandler::Start 0x00742DA0; the starts of Initialize 0x00747480:
/// 0x00742950, 0x007429F0, 0x00745630, 0x00742200, 0x00745920, 0x00746F00, 0x007452A0, 0x00743570, 0x00744870,
/// 0x00742C30, 0x007426D0, 0x00742770, 0x00742B70]
#[test]
fn a_start_puts_its_types_sub_actions_on_the_list() {
    let mut world = World::default();
    let hero = world.hero();
    world.get_mut(hero).expect("the hero").kind = ObjectType::Creature;
    let other = world.add(ObjectType::Creature, "o", "o", world.module(), Vec3::X);
    let with = |kind, ints: Vec<i32>| CommandData {
        kind,
        ints,
        ..CommandData::default()
    };
    let toward = |kind, target: u32| CommandData {
        objects: vec![target],
        ..of(kind)
    };
    // (case, the command, its sub-actions: (type, uninterruptible))
    let cases: [(&str, CommandData, Vec<(u32, bool)>); 16] = [
        ("a wait", with(WAIT, vec![500]), vec![(36, false)]),
        (
            "a sheathing: its wait, then the draw",
            with(SHEATHING, vec![1, 500]),
            vec![(36, false), (48, true)],
        ),
        (
            "a move to a location: delay, walk, turn",
            of(MOVE_TO_LOCATION),
            vec![(36, false), (14, false), (42, false)],
        ),
        ("a turn", of(TURN), vec![(42, false)]),
        (
            "a use: its walk and the use",
            toward(USE_OBJECT, other),
            vec![(4, false), (21, false)],
        ),
        ("a move to a creature", toward(MOVE_TO_OBJECT, other), vec![(15, false)]),
        (
            "a talk to a listener not there",
            toward(START_CONVERSATION, OBJECT_INVALID),
            vec![(12, false)],
        ),
        ("an attack, whose steps its start adds in the step", of(ATTACK), vec![]),
        (
            "a weapon switch with nothing drawn",
            of(SWITCH_WEAPON_SETS),
            vec![(22, true)],
        ),
        ("an equip", of(EQUIP_ITEM), vec![]),
        (
            "a script's play keeps its byte",
            with(PLAY_ANIMATION, vec![5, 0, 0, 1]),
            vec![(37, true)],
        ),
        ("a flight", of(FLY), vec![(47, false)]),
        ("a jump to an object", toward(JUMP_TO_OBJECT, other), vec![(32, false)]),
        ("a jump to a location", of(JUMP_TO_LOCATION), vec![(33, false)]),
        ("an effect's pose", of(EXECUTE_EFFECT), vec![(51, false)]),
        (
            "a deathblow, whose cast its start adds with the body",
            toward(DEATHBLOW, other),
            vec![],
        ),
    ];
    for (name, command, expected) in cases {
        let steps: Vec<(u32, bool)> = started(&world, &crate::game::NoTables, hero, &command)
            .iter()
            .map(|e| (e.action.number(), e.uninterruptible))
            .collect();
        assert_eq!(steps, expected, "{name}");
    }
}

/// When a UseAbility starts, its start shall put its approach, turn and pending step on the list giving way to a soft
/// clear, and its pending step the conjure and the cast not giving way. [UseAbilityStart 0x00743F50; UseAbilityPending
/// 0x007A83F0: AddSubAction(7, .., 0, 1, 0), AddSubAction(8, .., 0, 1, 0)]
#[test]
fn a_use_gives_way_to_a_soft_clear_until_its_conjure() {
    let casting = Casting {
        command: 1,
        ability: 3,
        target: 7,
        point: Vec3::ZERO,
        seen: Vec3::ZERO,
        vector: Vec3::ZERO,
        item: OBJECT_INVALID,
        row: crate::game::combat::ability::AbilityRow::default(),
        reach: Some(1.0),
        melee: false,
        loop_anim: None,
        flight: None,
        stance: None,
        moves: crate::game::combat::ability::UseMoves {
            approach: true,
            turn: true,
        },
        conjure: 0.0,
        conjure_effect: 0,
        conjure_speed: 1.0,
        walked_off: false,
        turning: false,
        approach_begun: false,
        turn_begun: false,
        aim_fire: false,
        approach: crate::game::approach::Approach::default(),
        phase: crate::game::cast::use_ability::CastPhase::Approach,
        load: None,
        loaded: None,
        shot: None,
        away: 0.0,
    };
    let bytes = |steps: &[Entry]| -> Vec<(u32, bool)> {
        steps.iter().map(|e| (e.action.number(), e.uninterruptible)).collect()
    };
    assert_eq!(
        bytes(&UseAbility::started(casting)),
        [(4, false), (39, false), (50, false)],
        "the start's"
    );
    assert_eq!(
        bytes(&UseAbility::queued_by_pending(casting)),
        [(7, true), (8, true)],
        "the pending step's"
    );
    let mut unread = casting;
    unread.row.conjure_unread = true;
    assert_eq!(
        bytes(&UseAbility::started(unread)),
        [(4, false), (39, false)],
        "no pending step without a conjure column"
    );
    assert!(SubActionList::of(UseAbility::started(casting)).front_gives_way());
    assert!(!SubActionList::of(UseAbility::queued_by_pending(casting).to_vec()).front_gives_way());
}

/// When a command's wait of 0 ms is first called, the runner shall immediately call what follows it in the same step.
/// [RunCurrentCommand 0x0073CB60; Wait 0x007A20C0 answers 1 for a length of 0; SheathingStart 0x007429F0]
#[test]
fn a_wait_of_zero_costs_no_step_of_what_follows_it() {
    let (mut s, c) = alone();
    let draw = s.cmd(c, COMMAND_UNSHEATHE_WEAPONS, &[]).remove(0);
    s.give(c, &draw);
    s.frame(FRAME_MS);
    assert_eq!(s.bodies[&c].sheathed.len(), 1, "the draw begins in the starting step");
}

/// When a wait of T ms starts, the wait shall count none of its starting step and answer 1 in the step at which the
/// owner's later timer steps sum to T. [Wait 0x007A20C0 takes its length on its first call; RunCurrentCommand
/// 0x0073CB60 adds each step's time, never past the length]
#[test]
fn a_wait_counts_the_owners_timer_steps_from_the_step_after_its_first() {
    /// A wait of three quarters of a second and steps of a quarter: times a binary float holds whole.
    const WAIT_SECONDS: f32 = 0.75;
    const STEP_MS: f32 = 250.0;
    /// The starting step's length: none of it counts.
    const START_MS: f32 = 2000.0;
    // (case, steps after the start, whether the wait has answered 1, whether the command has ended)
    const CASES: [(&str, usize, bool, bool); 3] = [
        ("two steps: 500 ms counted", 2, false, false),
        ("three steps: 750 ms, the wait answers 1", 3, true, false),
        ("four steps: ended at the head", 4, true, true),
    ];
    for (case, steps, done, ended) in CASES {
        let (mut s, c) = alone();
        let wait = s.wait(c, WAIT_SECONDS);
        s.give(c, &wait);
        s.frame(START_MS);
        for _ in 0..steps {
            s.frame(STEP_MS);
        }
        assert_eq!(s.w.finished(c), done && !ended, "{case}");
        assert_eq!(s.completes(c) == [(WAIT, SUCCESSFUL)], ended, "{case}");
    }
}

/// When a wait answers 1, the runner shall call what follows it in that step if the wait left some of the step's time,
/// else at the next update. [RunCurrentCommand 0x0073CB60: CMP EBP, EDX / JNC at 0x0073CBEC; SheathingStart 0x007429F0]
#[test]
fn what_follows_a_wait_runs_in_the_step_the_wait_runs_out() {
    /// The Sheathing with a wait, as the engine queues a draw with a delay (CCCreature::EnterCombat 0x006ABA40): int 0
    /// the draw, int 1 the ms.
    const WAIT_MS: i32 = 500;
    // (case, the steps' ms, the step (1 the starting one) in which the draw begins)
    const CASES: [(&str, f32, usize); 2] = [
        ("steps of 300 ms: the wait runs out 200 ms into the third", 300.0, 3),
        (
            "steps of 250 ms: the wait takes the whole third, the draw at the fourth",
            250.0,
            4,
        ),
    ];
    for (case, step_ms, begins) in CASES {
        let (mut s, c) = alone();
        s.w.add_command(
            c,
            CommandData {
                kind: SHEATHING,
                ints: vec![1, WAIT_MS],
                ..CommandData::default()
            },
        );
        for step in 1..=begins {
            s.frame(step_ms);
            assert_eq!(
                s.bodies[&c].sheathed.len(),
                usize::from(step == begins),
                "{case}: step {step}"
            );
        }
    }
}

/// When the owner's step is told 0 ms, the owner's step shall start a queued command and call no sub-action in it.
/// [RunCurrentCommand 0x0073CB60: the time used and the step's both 0, every sub-action passed by]
#[test]
fn a_step_of_no_time_calls_no_sub_action() {
    let (mut s, c) = alone();
    s.frame(FRAME_MS);
    let draw = s.cmd(c, COMMAND_UNSHEATHE_WEAPONS, &[]).remove(0);
    s.give(c, &draw);
    s.frame(0.0);
    assert_eq!(s.current(c), SHEATHING, "started in the step of 0 ms");
    assert!(s.bodies[&c].sheathed.is_empty(), "no sub-action called in it");
    s.frame(FRAME_MS);
    assert_eq!(
        s.bodies[&c].sheathed.len(),
        1,
        "the wait and the draw run at the next step"
    );
}

// COMMAND_COMPLETE.

/// When a command ends with its signal set, the command's end shall immediately give the owner's script
/// COMMAND_COMPLETE (36): creator and object 0 the owner, object 1 the command's object 0, ints its type and result.
/// [SendCommandComplete 0x00743DD0: 0x00743E57, 0x00743E63, 0x00743E74, 0x00743E27, 0x00743E85, 0x00743E99]
#[test]
fn command_complete_names_the_owner_the_commands_object_its_type_and_its_result() {
    /// Fixture: an ability id.
    const ABILITY: i32 = 10_001;
    /// (case, the command's type, its ints, whether its object 0 is the target, the result, object 1, int 2)
    struct Case(&'static str, i32, &'static [i32], bool, i32, bool, i32);
    const CASES: [Case; 6] = [
        Case(
            "a wait with no object: object 1 is -1",
            WAIT,
            &[],
            false,
            FAILURE,
            false,
            0,
        ),
        Case("a command's object 0 is object 1", WAIT, &[], true, FAILURE, true, 0),
        Case("an attack names its target", ATTACK, &[0], true, FAILED, true, 0),
        Case("a cleared command carries -2", ATTACK, &[0], true, CLEARED, true, 0),
        Case(
            "a UseAbility's int 2 is its ability",
            USE_ABILITY,
            &[ABILITY],
            true,
            FAILURE,
            true,
            ABILITY,
        ),
        Case(
            "another type's int 0 is no int 2",
            WAIT,
            &[ABILITY],
            false,
            FAILURE,
            false,
            0,
        ),
    ];
    for Case(case, kind, ints, aimed, result, object_1, int_2) in CASES {
        let (mut w, area, c) = owner();
        let t = creature(&mut w, area, 0, Vec3::X);
        let command = CommandData {
            kind,
            ints: ints.to_vec(),
            objects: if aimed { vec![t, c] } else { vec![] },
            ..CommandData::default()
        };
        let _ = completes(&mut w, c);
        if result == CLEARED {
            w.add_command(c, command);
            w.start_next(c, &crate::game::NoTables);
            w.clear_all_commands(&crate::game::NoTables, c);
        } else {
            failed(&mut w, c, command, result);
        }
        let e = the_complete(&mut w);
        assert_eq!((e.kind, e.creator, e.target), (COMMAND_COMPLETE, c, c), "{case}");
        let object = |i: usize| e.data.objects().get(i).copied().unwrap_or(OBJECT_INVALID);
        let int = |i: usize| e.data.ints().get(i).copied().unwrap_or(0);
        assert_eq!(object(0), c, "{case}");
        assert_eq!(object(1), if object_1 { t } else { OBJECT_INVALID }, "{case}");
        assert_eq!((int(0), int(1), int(2)), (kind, result, int_2), "{case}");
    }
    // The same through the stage: a success at the next step's head, objects [owner, target, -1].
    let (mut w, area, c) = owner();
    let t = w.add(ObjectType::Creature, "t", "t", area, Vec3::X);
    w.add_command(
        c,
        CommandData {
            kind: ATTACK,
            ints: vec![0],
            objects: vec![t],
            ..CommandData::default()
        },
    );
    let _ = w.take_due_for_test();
    w.start_next(c, &crate::game::NoTables);
    w.complete(&crate::game::NoTables, c, SUCCESSFUL);
    w.advance_step(&crate::game::NoTables);
    assert_eq!(
        the_complete(&mut w).data.objects(),
        [c, t, OBJECT_INVALID],
        "a success's event"
    );
}

/// If a creature's command ends with -9, then the command's end shall immediately give COMMAND_COMPLETE the path's
/// blocker as object 2. [SendCommandComplete 0x00743DD0: 0x00743EC3, 0x00743ED8, SetObject(2, PathBlocker) 0x00743EE8]
#[test]
fn command_complete_names_the_blocker_of_a_creatures_minus_nine() {
    // (case, whether the owner is a creature, the result, whether object 2 is the blocker)
    const CASES: [(&str, bool, i32, bool); 3] = [
        ("a creature's -9 names the blocker", true, PATH_ACTION_REQUIRED, true),
        ("a creature's other failure names none", true, FAILURE, false),
        ("a placeable's -9 names none", false, PATH_ACTION_REQUIRED, false),
    ];
    for (case, is_creature, result, named) in CASES {
        let (mut w, area, c) = owner();
        let blocker = w.add(ObjectType::Placeable, "door", "door", area, Vec3::new(2.0, 0.0, 0.0));
        // The blocker the creature's path search found (`PathBlocker` 0x006A7E10); a placeable has no path search.
        w.insert_path_blocker(c, blocker);
        let o = if is_creature { c } else { placeable(&mut w, area) };
        let _ = completes(&mut w, o);
        failed(&mut w, o, of(WAIT), result);
        let e = the_complete(&mut w);
        assert_eq!(e.data.ints()[1], result, "{case}");
        assert_eq!(
            e.data.objects().get(2).copied().unwrap_or(OBJECT_INVALID),
            if named { blocker } else { OBJECT_INVALID },
            "{case}"
        );
    }
}

/// Whenever COMMAND_COMPLETE's script runs, GetPreviousCommand shall answer the ended command and GetCurrentCommand
/// none. [EndShared 0x00746900 empties the current slot and calls SetPreviousCommand before SendCommandComplete
/// 0x00743DD0]
#[test]
fn during_command_complete_the_ended_command_is_the_previous_one_and_none_is_current() {
    let (mut s, c) = alone();
    s.listen(c, Vec::new());
    let (wait, turn) = (s.wait(c, 0.1), s.cmd(c, COMMAND_TURN, &[F(30.0)]).remove(0));
    s.give(c, &wait);
    s.give(c, &turn);
    s.frame(100.0);
    s.frame(100.0);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 0);
    s.frame(100.0);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 1);
    assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (WAIT, SUCCESSFUL));
    assert_eq!((s.seen(c, "cur"), s.seen(c, "prev")), (0, WAIT));
    assert_eq!(s.seen(c, "queued"), 1, "the next command not yet started");
}

/// If a command was queued with its signal clear, then its end shall never send COMMAND_COMPLETE, however it ends.
/// [EndShared 0x00746900: CMP [EBX + 0x8], 0 at 0x007469EA; QueueNewCommand 0x0073D000 writes the word, 0x0073D03A]
#[test]
fn a_command_with_its_signal_clear_sends_no_command_complete() {
    // (case, the signal clear, how it ends: None at its next step's head, else a failure or a clear)
    const CASES: [(&str, bool, Option<i32>); 5] = [
        ("a silent wait run out", true, None),
        ("a silent wait failing", true, Some(FAILURE)),
        ("a silent wait cleared", true, Some(CLEARED)),
        ("a signalled wait failing sends one", false, Some(FAILURE)),
        ("a signalled wait cleared sends one", false, Some(CLEARED)),
    ];
    for (case, silent, by) in CASES {
        let (mut s, c) = alone();
        s.w.add_command(c, CommandData { silent, ..wait_of(0.1) });
        match by {
            None => s.frames(4),
            Some(CLEARED) => {
                s.frame(FRAME_MS);
                s.w.clear_all_commands(&crate::game::NoTables, c);
            }
            Some(result) => {
                s.frame(FRAME_MS);
                s.w.complete(&crate::game::NoTables, c, result);
            }
        }
        assert_eq!(
            (s.current(c), s.previous(c)),
            (0, WAIT),
            "{case}: the previous command all the same"
        );
        let sent = s.queued().iter().filter(|(_, e)| e.kind == COMMAND_COMPLETE).count();
        assert_eq!(sent, usize::from(!silent), "{case}");
    }
    assert!(
        !CommandData::default().silent,
        "a script's command signals (the constructor's 1, 0x00741F1D)"
    );
}

/// When the engine queues its idle commands, the engine shall queue them with the signal clear: the idle twitch's
/// animations and the draw or sheathe of entering, leaving or rechecking combat. [QueueNewCommand 0x0073D000 with a
/// last argument of 0 at 0x006AB838, 0x006AB8C5, 0x006A865E, 0x006ABB0F, 0x006ABD15]
#[test]
fn the_engines_idle_commands_are_queued_silent() {
    let twitch = crate::animation::idle_twitch::queued_commands(true, crate::animation::idle_twitch::TWITCH_FIRST);
    assert_eq!(
        twitch.iter().map(|c| (c.kind, c.silent)).collect::<Vec<_>>(),
        [(PLAY_ANIMATION, true), (PLAY_ANIMATION, true)],
        "the twitch's two animations"
    );
    for fighting in [true, false] {
        let c = crate::game::combat::combat_state::weapon_command(fighting, || 0);
        assert_eq!((c.kind, c.silent), (SHEATHING, true), "entering combat {fighting}");
    }
    let (mut w, _, c) = owner();
    w.creature_data_mut(c).combat.set_keeps_weapons_drawn(true);
    assert_eq!(
        crate::world::creature::drawn_weapons::recheck_weapons_drawn(&mut w, c, false),
        crate::world::creature::drawn_weapons::Recheck::Queued
    );
    let queued = w.orders(c).unwrap().commands.back().cloned().unwrap();
    assert_eq!((queued.kind, queued.silent), (SHEATHING, true), "the recheck's draw");
    let _ = completes(&mut w, c);
    w.start_next(c, &crate::game::NoTables);
    w.clear_all_commands(&crate::game::NoTables, c);
    assert!(completes(&mut w, c).is_empty(), "its clear sends nothing");
}

/// When the owner's step ends a command (its success at the head or a failure), the command's end shall immediately run
/// its COMMAND_COMPLETE on the owner's script, inside the step. [SendCommandComplete 0x00743DD0: +0x4C 1 at 0x00743EED,
/// RunEventScript at 0x00743EFA; StepCommands 0x0073D377, 0x0073D436]
#[test]
fn a_steps_end_runs_command_complete_inside_the_step() {
    // A success at the head (the recorder's count is set before the step returns).
    let (mut s, c) = alone();
    s.listen(c, Vec::new());
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.frame(100.0);
    s.frame(100.0);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 0);
    s.frame(100.0);
    assert_eq!(
        (s.ran(c, COMMAND_COMPLETE), s.seen(c, "i1")),
        (1, SUCCESSFUL),
        "a success"
    );
    // A failure in the step.
    let (mut s, c, target) = duel();
    s.listen(c, Vec::new());
    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
    s.give(c, &attack);
    s.frames(2);
    s.w.destroy(target);
    s.frame(FRAME_MS);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 1, "run before the step returned");
    assert_eq!(
        (s.seen(c, "i0"), s.seen(c, "i1")),
        (ATTACK, TARGET_DESTROYED),
        "a failure"
    );
    // At the world's end call: the event delivered inside the end, the creature's records reset when it returns.
    let (mut w, _, c) = owner();
    w.add_command(c, wait_of(1.0));
    w.add_command(c, wait_of(1.0));
    w.start_next(c, &crate::game::NoTables);
    w.creature_data_mut(c).cast.ability = 9;
    w.take_raised_now();
    w.complete(&crate::game::NoTables, c, FAILURE);
    assert!(
        w.take_raised_now()
            .iter()
            .any(|(to, e)| *to == c && e.kind == COMMAND_COMPLETE),
        "delivered inside the end"
    );
    assert_eq!(w.creature_data(c).cast, CastRecord::RESET);
}

/// When a clear ends a command, the command's end shall queue its COMMAND_COMPLETE due now, to the owner, run at the
/// next drain and not inside the clear. [SendCommandComplete 0x00743DD0: AddEventDeltaTime(0, 0, id, id, 10, ev) at
/// 0x00743F2C]
#[test]
fn a_clears_command_complete_is_queued_for_the_next_drain() {
    let (mut s, c) = alone();
    s.listen(c, Vec::new());
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    s.frame(FRAME_MS);
    s.clear(c, false);
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 0, "not run inside the clear");
    s.drain();
    assert_eq!((s.ran(c, COMMAND_COMPLETE), s.seen(c, "i1")), (1, CLEARED));
    // Queued due now.
    let (mut w, _, c) = owner();
    w.add_command(c, of(WAIT));
    w.start_next(c, &crate::game::NoTables);
    let _ = completes(&mut w, c);
    w.clock_mut().now = 4.0;
    w.clear_all_commands(&crate::game::NoTables, c);
    let mut queued: Vec<Queued> = std::iter::from_fn(|| w.next_given())
        .filter(|q| q.event.kind == COMMAND_COMPLETE)
        .collect();
    assert_eq!(queued.len(), 1);
    let q = queued.remove(0);
    assert_eq!(
        (q.at, q.event.target, q.event.data.ints()[1]),
        (w.world_ms(), c, CLEARED)
    );
}

/// Whenever the world is held, the delayed event queue shall keep a clear's COMMAND_COMPLETE until the hold ends, and a
/// step's end's shall be delivered all the same. [SendCommandComplete 0x00743DD0: AddEventDeltaTime at 0x00743F2C
/// against RunEventScript at 0x00743EFA]
#[test]
fn a_held_world_keeps_a_clears_command_complete_and_not_a_steps() {
    let (mut w, _, c) = owner();
    w.add_command(c, of(WAIT));
    w.start_next(c, &crate::game::NoTables);
    let _ = completes(&mut w, c);
    w.set_held(true);
    w.clear_all_commands(&crate::game::NoTables, c);
    assert!(completes(&mut w, c).is_empty(), "a clear's kept while held");
    w.set_held(false);
    assert_eq!(completes(&mut w, c), [(WAIT, CLEARED)], "given once let go");
    w.add_command(c, of(WAIT));
    w.start_next(c, &crate::game::NoTables);
    w.set_held(true);
    w.complete(&crate::game::NoTables, c, FAILURE);
    assert_eq!(completes(&mut w, c), [(WAIT, FAILURE)], "a step's end's while held");
}

/// When the success's COMMAND_COMPLETE script queues a command, the owner's step shall start it in that same step.
/// [StepCommands 0x0073D320: StartNextCommand at 0x0073D37C after the head's end; SendCommandComplete 0x00743EFA]
#[test]
fn a_command_queued_by_the_successs_command_complete_starts_in_that_step() {
    let (mut s, c) = alone();
    // AddCommand(OBJECT_SELF, CommandTurn(30.0), FALSE, FALSE, 0), once: for the Wait's end.
    let queue_a_turn = vec![
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Const(F(30.0)),
        Op::Action {
            command: COMMAND_TURN,
            args: 1,
        },
        Op::SelfObject,
        Op::Action {
            command: ADD_COMMAND,
            args: 5,
        },
        // The command's answer.
        Op::MovSp(-4),
    ];
    s.listen(c, on(COMMAND_COMPLETE, queue_a_turn));
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.frame(100.0);
    s.frame(100.0);
    assert_eq!((s.current(c), s.ran(c, COMMAND_COMPLETE)), (WAIT, 0));
    s.frame(100.0);
    assert_eq!((s.ran(c, COMMAND_COMPLETE), s.previous(c)), (1, WAIT));
    assert_eq!(
        (s.current(c), s.waiting(c)),
        (TURN, vec![]),
        "queued by the handler, started in the same step"
    );
}

/// If the step's head ends a finished command whose signal is clear, then its end shall never run another end's
/// COMMAND_COMPLETE still waiting on the queue. [EndShared 0x00746900 at 0x007469EA; StepCommands 0x0073D377]
#[test]
fn a_silent_end_at_the_steps_head_runs_no_earlier_event() {
    struct Returns;
    impl crate::scripting::events::Scripts for Returns {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "s").then(|| Arc::new(Script::assemble("s", vec![Op::Retn])))
        }
    }
    let (mut w, _, c) = owner();
    w.script_state_mut(c).unwrap().script = "s".into();
    w.add_command(c, of(WAIT));
    w.start_next(c, &crate::game::NoTables);
    w.clear_all_commands(&crate::game::NoTables, c);
    w.add_command(
        c,
        CommandData {
            silent: true,
            ..of(WAIT)
        },
    );
    w.start_next(c, &crate::game::NoTables);
    w.complete(&crate::game::NoTables, c, SUCCESSFUL);
    crate::test_support::install_scripts(&mut w, Returns, None);
    end_finished_command(&mut w, &crate::game::NoTables, c);
    assert!(w.take_delivered_now().ran.is_empty(), "no script run by the silent end");
    assert!(
        w.orders(c).unwrap().previous.as_ref().is_some_and(|q| q.silent),
        "the silent wait is the previous one"
    );
    assert_eq!(completes(&mut w, c), [(WAIT, CLEARED)], "the clear's event still waits");
}

// The end, whatever the type.

/// The command types with an end in the table: 1 to 42 but 34 and 35, which Initialize 0x00747480 leaves 0.
fn handled_types() -> impl Iterator<Item = i32> {
    /// The last command type, commands.gda's row 42.
    const LAST_TYPE: i32 = 42;
    (1..=LAST_TYPE).filter(|t| !matches!(t, 34 | 35))
}

/// When a command ends, whatever its type, owner or result, the command's end shall immediately make it the owner's
/// previous command, the one GetPreviousCommand answers, in place of the one before. [EndShared 0x00746900:
/// SetCurrentCommand 0x0073CB20 at 0x007469E5, the earlier one released at 0x0073CB42; every end handler of Initialize
/// 0x00747480 chains to it]
#[test]
fn every_end_makes_the_command_the_previous_one() {
    for kind in handled_types() {
        for status in RESULTS {
            let (mut w, area, c) = owner();
            let p = placeable(&mut w, area);
            for o in [c, p] {
                w.command_ended(
                    &crate::game::NoTables,
                    o,
                    &CommandData {
                        ints: vec![5],
                        ..of(kind)
                    },
                    status,
                    status != CLEARED,
                );
                assert_eq!(
                    previous_of(&mut w, o),
                    (kind, vec![5]),
                    "type {kind}, result {status}, object {o}"
                );
            }
        }
    }
    // The latest end replaces the one before.
    let (mut w, _, c) = owner();
    for n in [1, 2] {
        failed(
            &mut w,
            c,
            CommandData {
                ints: vec![n],
                ..of(WAIT)
            },
            FAILURE,
        );
    }
    assert_eq!(previous_of(&mut w, c), (WAIT, vec![2]));
}

/// When a command ends, whatever its type, the command's end shall immediately send COMMAND_COMPLETE with its type and
/// result. [Initialize 0x00747480: each type's end reaches EndShared 0x00746900, e.g. the store at 0x00747528]
#[test]
fn every_types_end_sends_command_complete() {
    for kind in handled_types() {
        let (mut w, _, c) = owner();
        let _ = completes(&mut w, c);
        w.command_ended(&crate::game::NoTables, c, &of(kind), SUCCESSFUL, true);
        assert_eq!(completes(&mut w, c), [(kind, SUCCESSFUL)], "type {kind}");
    }
}

/// When a creature's command ends, the command's end shall immediately reset its cast record, both hands' attack
/// records and its attack and aim times, whatever the command's type and however it ended. [EndShared 0x00746900:
/// 0x00746A7A, 0x00746A85, 0x00746A97..0x00746AB5, CastRecord::Reset 0x00695420 at 0x00746ABF]
#[test]
fn every_end_resets_the_creatures_combat_records() {
    // (case, how it ends: the result, None at the next step's head; the signal clear)
    const CASES: [(&str, Option<i32>, bool); 4] = [
        ("a success at the head", None, false),
        ("a failure in the step", Some(FAILURE), false),
        ("a clear, before its queued event", Some(CLEARED), false),
        ("a silent failure", Some(FAILURE), true),
    ];
    for (case, by, silent) in CASES {
        let (mut w, _, c) = owner();
        w.add_command(c, CommandData { silent, ..wait_of(1.0) });
        w.start_next(c, &crate::game::NoTables);
        w.creature_data_mut(c).cast.ability = 9;
        w.creature_data_mut(c).attack.hands = [Hand {
            result: 1,
            target: 5,
            effect: 3,
        }; 2];
        w.creature_data_mut(c).combat.set_attack_duration(1.5);
        w.creature_data_mut(c).combat.set_aim_loop_duration(0.5);
        match by {
            None => {
                w.complete(&crate::game::NoTables, c, SUCCESSFUL);
                w.advance_step(&crate::game::NoTables);
            }
            Some(CLEARED) => w.clear_all_commands(&crate::game::NoTables, c),
            Some(result) => w.complete(&crate::game::NoTables, c, result),
        }
        assert_eq!(w.creature_data(c).cast, CastRecord::RESET, "{case}");
        assert_eq!(w.creature_data(c).attack.hands, [Hand::RESET; 2], "{case}");
        for hand in w.creature_data(c).attack.hands {
            assert_eq!(
                (hand.result, hand.target, hand.effect),
                (0, OBJECT_INVALID, -1),
                "{case}"
            );
        }
        assert_eq!(
            (
                w.creature_data(c).combat.attack_duration_ms(),
                w.creature_data(c).combat.aim_loop_ms()
            ),
            (0, 0),
            "{case}"
        );
    }
    for kind in handled_types() {
        let (mut w, _, c) = owner();
        w.creature_data_mut(c).cast.ability = 7;
        w.command_ended(&crate::game::NoTables, c, &of(kind), SUCCESSFUL, false);
        assert_eq!(w.creature_data(c).cast, CastRecord::RESET, "type {kind}");
    }
}

/// When a creature's command ends, the command's end shall immediately let go a shot it loaded and did not fire.
/// [EndShared 0x00746900: ReleaseLookAtAndProjectiles 0x00745D70 at 0x00746A6F]
#[test]
fn every_end_lets_go_the_loaded_shot() {
    let (mut w, _, c) = owner();
    w.loaded_shots_mut(c).unwrap().on_anim_event_projectile_load(7);
    failed(
        &mut w,
        c,
        CommandData {
            silent: true,
            ..of(WAIT)
        },
        FAILURE,
    );
    let loaded = w.loaded_shots(c).unwrap();
    assert!(!loaded.look_loaded && loaded.queue.is_empty());
}

/// When a creature's command ends, the command's end shall immediately clear its root motion's ease and lunge.
/// [EndShared 0x00746900 at 0x00746AD3..0x00746AE1]
#[test]
fn every_end_clears_the_root_motion_flags() {
    let (mut w, _, c) = owner();
    w.creature_data_mut(c).root_motion.run_without_clip();
    failed(
        &mut w,
        c,
        CommandData {
            silent: true,
            ..of(WAIT)
        },
        FAILURE,
    );
    assert!(!w.creature_data(c).root_motion.is_lunging());
}

/// When a creature's command ends, signalled or silent, the command's end shall immediately ask its body to resume its
/// look-at. [EndShared 0x00746900: ResumeLookAt 0x006A0040 at 0x00746A88]
#[test]
fn every_end_resumes_the_look_at() {
    for silent in [false, true] {
        let (mut w, _, c) = owner();
        w.clear_look_at_writes();
        failed(&mut w, c, CommandData { silent, ..of(WAIT) }, FAILURE);
        assert!(crate::test_support::look_at_resumes(&w, c) > 0, "silent {silent}");
    }
}

/// When a creature's command ends, signalled or silent, the command's end shall immediately roll its idle twitch's
/// countdown again. [EndShared 0x00746900: ResetTwitchCountdown(0) 0x006A59D0 at 0x00746A90]
#[test]
fn every_end_resets_the_idle_twitch() {
    for silent in [false, true] {
        let (mut w, _, c) = owner();
        w.take_twitch_reset(c);
        failed(&mut w, c, CommandData { silent, ..of(WAIT) }, FAILURE);
        assert!(w.twitch_reset_due(c), "silent {silent}");
    }
}

/// If the owner is no creature, then the command's end shall never ask a body for the creature's part of the end.
/// [EndShared 0x00746900: the creature cast, slot +0x10, null at 0x00746A04]
#[test]
fn an_object_that_is_no_creature_has_no_creatures_end() {
    let (mut w, area, c) = owner();
    let p = placeable(&mut w, area);
    w.take_all_command_ends();
    failed(&mut w, p, of(WAIT), FAILURE);
    assert!(
        w.all_command_ends().iter().all(|e| e.object != p),
        "none for the placeable"
    );
    failed(
        &mut w,
        c,
        CommandData {
            silent: true,
            ..of(WAIT)
        },
        FAILURE,
    );
    assert!(
        w.all_command_ends().iter().any(|e| e.object == c),
        "the creature's asked"
    );
}

// The ends by type.

/// When a move ends with any result but 1, or any turn ends, the type's end shall immediately drop the creature's
/// walk with no stop clip. [MoveToLocationEnd 0x00746D60 at 0x00746D75..0x00746D7D, MoveToPointsEnd 0x00746DC0,
/// MoveToObjectEnd 0x00746DD0 (Drive's too), TurnEnd 0x00746E10, DropWalk 0x006A2A20]
#[test]
fn a_move_that_did_not_succeed_and_any_turn_drop_the_walk() {
    // (case, the type, the result, whether the owner is a creature, whether the walk is dropped)
    type Case = (&'static str, i32, i32, bool, bool);
    const CASES: [Case; 18] = [
        ("a move to a location cleared", MOVE_TO_LOCATION, CLEARED, true, true),
        ("a move to a location failing", MOVE_TO_LOCATION, -4, true, true),
        (
            "a move to a location failing otherwise",
            MOVE_TO_LOCATION,
            FAILURE,
            true,
            true,
        ),
        (
            "a move to a location arriving",
            MOVE_TO_LOCATION,
            SUCCESSFUL,
            true,
            false,
        ),
        ("a move through places cleared", MOVE_TO_POINTS, CLEARED, true, true),
        ("a move through places failing", MOVE_TO_POINTS, FAILED, true, true),
        (
            "a move through places arriving",
            MOVE_TO_POINTS,
            SUCCESSFUL,
            true,
            false,
        ),
        ("a move to an object failing", MOVE_TO_OBJECT, -4, true, true),
        ("a move to an object arriving", MOVE_TO_OBJECT, SUCCESSFUL, true, false),
        ("a drive cleared", DRIVE, CLEARED, true, true),
        ("a drive arriving", DRIVE, SUCCESSFUL, true, false),
        ("a turn done", TURN, SUCCESSFUL, true, true),
        ("a turn failing", TURN, FAILED, true, true),
        ("a wait cleared", WAIT, CLEARED, true, false),
        ("an equip failing", EQUIP_ITEM, FAILED, true, false),
        ("an unequip done", UNEQUIP_ITEM, SUCCESSFUL, true, false),
        ("a placeable's move failing", MOVE_TO_LOCATION, -4, false, false),
        ("a placeable's move cleared", MOVE_TO_LOCATION, CLEARED, false, false),
    ];
    for (case, kind, status, is_creature, drops) in CASES {
        let (mut w, area, c) = owner();
        let o = if is_creature { c } else { placeable(&mut w, area) };
        w.take_all_command_ends();
        w.command_ended(&crate::game::NoTables, o, &of(kind), status, status != CLEARED);
        assert_eq!(w.walk_dropped(o), drops, "{case}");
    }
}

/// If the owner's deactivation is pending when a move or a PlayAnimation ends, then the type's end shall immediately
/// make it inactive after the shared end, its waiting commands not static dropped. [MoveToLocationEnd 0x00746D60: the
/// byte +0x421 at 0x00746D87, slot +0x140(0) at 0x00746DA9; MoveToPointsEnd 0x00746DC0; PlayAnimationEnd 0x00746E80 at
/// 0x00746ED0, 0x00746EEF; ClearAllCommands(1, 1) 0x0073C930]
#[test]
fn a_move_or_animation_ending_with_a_pending_deactivation_deactivates_its_owner() {
    // (case, the type, the result, the signal clear, the mark set, whether inactive after)
    type Case = (&'static str, i32, i32, bool, bool, bool);
    const CASES: [Case; 14] = [
        ("a move arriving", MOVE_TO_LOCATION, SUCCESSFUL, false, true, true),
        ("a move failing", MOVE_TO_LOCATION, -4, false, true, true),
        ("a move cleared", MOVE_TO_LOCATION, CLEARED, false, true, true),
        (
            "a move through places arriving",
            MOVE_TO_POINTS,
            SUCCESSFUL,
            false,
            true,
            true,
        ),
        ("a move through places failing", MOVE_TO_POINTS, -4, false, true, true),
        (
            "a move through places cleared",
            MOVE_TO_POINTS,
            CLEARED,
            false,
            true,
            true,
        ),
        ("an animation done", PLAY_ANIMATION, SUCCESSFUL, false, true, true),
        ("an animation failing", PLAY_ANIMATION, FAILED, false, true, true),
        ("an animation cleared", PLAY_ANIMATION, CLEARED, false, true, true),
        (
            "a silent animation failing, with no event to wait for",
            PLAY_ANIMATION,
            FAILURE,
            true,
            true,
            true,
        ),
        ("a wait does not deactivate", WAIT, SUCCESSFUL, false, true, false),
        (
            "an unmarked move stays active",
            MOVE_TO_LOCATION,
            SUCCESSFUL,
            false,
            false,
            false,
        ),
        (
            "an unmarked move cleared stays active",
            MOVE_TO_LOCATION,
            CLEARED,
            false,
            false,
            false,
        ),
        (
            "an unmarked animation stays active",
            PLAY_ANIMATION,
            FAILED,
            false,
            false,
            false,
        ),
    ];
    for (case, kind, status, silent, marked, inactive) in CASES {
        let (mut w, _, c) = owner();
        for is_static in [false, true] {
            w.orders_mut(c)
                .unwrap()
                .commands
                .push_back(CommandData { is_static, ..of(WAIT) });
        }
        w.activity_mut(c).unwrap().deactivating = marked;
        w.command_ended(
            &crate::game::NoTables,
            c,
            &CommandData { silent, ..of(kind) },
            status,
            status != CLEARED,
        );
        let a = w.activity(c).unwrap();
        assert_eq!(a.active, !inactive, "{case}");
        if inactive {
            assert!(!a.deactivating, "{case}: the mark cleared");
            assert_eq!(
                w.orders(c)
                    .unwrap()
                    .commands
                    .iter()
                    .map(|q| q.is_static)
                    .collect::<Vec<_>>(),
                [true],
                "{case}: the static kept"
            );
        } else if kind != WAIT {
            assert_eq!(w.orders(c).unwrap().commands.len(), 2, "{case}: the queue untouched");
        }
    }
    // Through the stage: a creature's move with bDeactivateAtEnd, cleared, leaves it inactive to a script.
    let (mut s, c) = alone();
    let here = crate::test_support::location_cell();
    let walk = s.cmd(c, COMMAND_MOVE_TO_LOCATION, &[here, I(1), I(1)]).remove(0);
    s.give(c, &walk);
    s.frame(FRAME_MS);
    s.clear(c, true);
    assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_LOCATION));
    assert!(!s.w.activity(c).unwrap().active);
    assert!(!active(&mut s, c), "GetObjectActive answers false");
    assert!(s.completes(c).iter().any(|&(kind, _)| kind == MOVE_TO_LOCATION));
}

/// If the owner whose deactivation is pending is a member of the active party, then a move's or PlayAnimation's end
/// shall only clear the mark, the owner left active with its queue. [CCCreature::SetActive 0x006B5D90, IsFollower]
#[test]
fn a_party_members_pending_deactivation_is_only_cleared() {
    for kind in [MOVE_TO_LOCATION, PLAY_ANIMATION] {
        let (mut w, _, c) = owner();
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        w.activity_mut(c).unwrap().deactivating = true;
        w.orders_mut(c).unwrap().commands.push_back(of(WAIT));
        w.command_ended(&crate::game::NoTables, c, &of(kind), SUCCESSFUL, true);
        let a = w.activity(c).unwrap();
        assert!(a.active && !a.deactivating, "type {kind}");
        assert_eq!(w.orders(c).unwrap().commands.len(), 1, "type {kind}");
    }
}

/// If the owner's deactivation is marked only once a move's end has run, then that end shall never deactivate it.
/// [MoveToLocationEnd 0x00746D60: the mark read at 0x00746D87, before EndShared at 0x00746D91, and not again]
#[test]
fn a_mark_set_after_a_moves_end_is_not_carried_out_by_it() {
    let (mut w, _, c) = owner();
    failed(&mut w, c, of(MOVE_TO_LOCATION), -4);
    w.activity_mut(c).unwrap().deactivating = true;
    let o = w.activity(c).unwrap();
    assert!(o.active && o.deactivating);
}

/// When a flight, an ExecuteEffect or a deathblow ends, the type's end shall immediately give the creature its
/// controller back: interaction count 1, a manual placement ended with a snap to the ground inside the end. [FlyEnd
/// 0x00747330, ExecuteEffectEnd 0x00747250 at 0x0074727F and 0x0074728E, DeathblowEnd 0x00747360; EnableControllerCollision
/// 0x006A0E10, EndManualPlacement 0x006BA870, SnapToGround 0x006B1790]
#[test]
fn a_flight_effect_or_deathblow_end_gives_the_controller_back() {
    // (case, the type, the result, the count before, a manual placement, whether given back)
    type Case = (&'static str, i32, i32, i32, bool, bool);
    const CASES: [Case; 13] = [
        ("a flight arriving", FLY, SUCCESSFUL, 0, true, true),
        ("a flight failing", FLY, FAILED, 0, true, true),
        ("a flight cleared", FLY, CLEARED, 0, true, true),
        ("a flight from a count of 2", FLY, FAILED, 2, false, true),
        ("a flight with no placement: no snap", FLY, FAILED, 0, false, true),
        ("an effect arriving", EXECUTE_EFFECT, SUCCESSFUL, 0, true, true),
        ("an effect failing from 2", EXECUTE_EFFECT, FAILED, 2, true, true),
        ("an effect cleared", EXECUTE_EFFECT, CLEARED, 0, true, true),
        ("a deathblow done", DEATHBLOW, SUCCESSFUL, 0, false, true),
        ("a deathblow failing", DEATHBLOW, FAILED, 0, false, true),
        (
            "a wait's end is the shared end alone",
            WAIT,
            SUCCESSFUL,
            0,
            false,
            false,
        ),
        (
            "an equip's end is the shared end alone",
            EQUIP_ITEM,
            FAILED,
            0,
            false,
            false,
        ),
        (
            "an unequip's end is the shared end alone",
            UNEQUIP_ITEM,
            SUCCESSFUL,
            0,
            false,
            false,
        ),
    ];
    for (case, kind, status, before, placed, given_back) in CASES {
        let (mut w, _, c) = owner();
        set_controller_interaction_count(&mut w, c, before);
        if placed {
            w.place_mut(c).unwrap().placement.manual = true;
        }
        w.command_ended(&crate::test_support::GROUNDED, c, &of(kind), status, status != CLEARED);
        let place = w.place(c).unwrap();
        let count = Some(w.creature_data(c).controller.interaction_count);
        assert_eq!(count, Some(if given_back { 1 } else { before }), "{case}");
        if given_back {
            if kind == FLY {
                assert!(
                    crate::ai::movement::controller_included(&w, c),
                    "{case}: counted in the others' sweeps"
                );
            }
            assert!(!place.placement.manual, "{case}: the placement ended");
            assert_eq!(
                crate::test_support::snapped(&w, c),
                placed,
                "{case}: snapped only from a placement"
            );
        }
    }
    // A flight's own placement, as its collision was taken off (DisableControllerCollision 0x007A2F86).
    let (mut w, _, c) = owner();
    w.add_command(c, of(FLY));
    w.start_next(c, &crate::game::NoTables);
    disable_controller_collision(&mut w, c);
    w.clear_all_commands(&crate::test_support::GROUNDED, c);
    assert_eq!(w.creature_data(c).controller.interaction_count, 1);
    assert!(
        crate::test_support::snapped(&w, c),
        "the flight's placement ended with a snap"
    );
}

/// If the owner of an ending flight or ExecuteEffect is no creature, then the type's end shall never touch its
/// controller, placement or sync rate. [FlyEnd 0x00747330: JZ at 0x00747343; ExecuteEffectEnd 0x00747250 at 0x0074726B]
#[test]
fn a_flight_or_effect_end_leaves_an_object_that_is_no_creature() {
    for kind in [FLY, EXECUTE_EFFECT] {
        for status in RESULTS {
            let (mut w, area, c) = owner();
            let p = placeable(&mut w, area);
            w.place_mut(p).unwrap().placement.manual = true;
            running_rate(&mut w, p, c);
            w.command_ended(&crate::test_support::GROUNDED, p, &of(kind), status, false);
            let place = w.place(p).unwrap();
            assert!(w.creature(p).is_none(), "type {kind}, result {status}");
            assert!(place.placement.manual, "type {kind}, result {status}");
            assert!(!crate::test_support::snapped(&w, p), "type {kind}, result {status}");
            assert_eq!(rate(&w, p), 1.0, "type {kind}, result {status}");
        }
    }
}

/// A sync record of `owner` bound to `partner` and walking at a positive rate.
fn running_rate(w: &mut World, owner: u32, partner: u32) {
    let r = w.sync_align_mut(owner).unwrap().record_mut();
    r.creature = Some(partner);
    r.a = Some(1);
    r.b = Some(2);
    r.rate = 1.0;
}

fn rate(w: &World, owner: u32) -> f32 {
    w.sync_align(owner).unwrap().record().unwrap().rate
}

/// When a creature's ExecuteEffect or PlayAnimation ends, the type's end shall immediately turn its running sync rate
/// to the reverse. [ReverseIfPositive 0x007C1A30 from ExecuteEffectEnd 0x00747250 at 0x00747298 and PlayAnimationEnd
/// 0x00746E80 at 0x00746EC7]
#[test]
fn an_effect_or_animation_end_reverses_the_creatures_sync_rate() {
    // (case, the type, the result, the rate after)
    const CASES: [(&str, i32, i32, f32); 7] = [
        ("an effect arriving", EXECUTE_EFFECT, SUCCESSFUL, REVERSE_RATE),
        ("an effect failing", EXECUTE_EFFECT, FAILED, REVERSE_RATE),
        ("an effect cleared", EXECUTE_EFFECT, CLEARED, REVERSE_RATE),
        ("an animation done", PLAY_ANIMATION, SUCCESSFUL, REVERSE_RATE),
        ("an animation failing", PLAY_ANIMATION, FAILED, REVERSE_RATE),
        ("an animation cleared", PLAY_ANIMATION, CLEARED, REVERSE_RATE),
        ("a wait leaves it running", WAIT, SUCCESSFUL, 1.0),
    ];
    for (case, kind, status, after) in CASES {
        let (mut w, area, c) = owner();
        let partner = creature(&mut w, area, 1, Vec3::ZERO);
        running_rate(&mut w, c, partner);
        w.command_ended(&crate::game::NoTables, c, &of(kind), status, false);
        assert_eq!(rate(&w, c), after, "{case}");
    }
    // A placeable's animation leaves its record.
    let (mut w, area, c) = owner();
    let p = placeable(&mut w, area);
    running_rate(&mut w, p, c);
    w.command_ended(&crate::game::NoTables, p, &of(PLAY_ANIMATION), SUCCESSFUL, false);
    assert_eq!(rate(&w, p), 1.0, "a placeable's animation");
}

/// When a creature's ExecuteEffect ends, the type's end shall immediately stop the rate of the partner its sync link
/// names. [ExecuteEffectEnd 0x00747250: StopPartnerRate 0x007C1EA0 at 0x0074729F]
#[test]
fn an_effect_end_stops_the_partners_sync_rate() {
    for status in RESULTS {
        let (mut w, area, c) = owner();
        let partner = creature(&mut w, area, 1, Vec3::ZERO);
        running_rate(&mut w, c, partner);
        running_rate(&mut w, partner, c);
        w.sync_align_mut(c).unwrap().partner = Some(partner);
        w.command_ended(&crate::game::NoTables, c, &of(EXECUTE_EFFECT), status, false);
        assert_eq!(rate(&w, partner), 0.0, "result {status}");
    }
}

/// A paralysis as its handler leaves it (ApplyParalyze 0x007A05B0: priority 998 at 0x007A05D0).
fn paralysis(id: i32) -> EffectData {
    EffectData {
        id,
        kind: TYPE_PARALYZE,
        priority: PARALYZE_PRIORITY,
        ..EffectData::default()
    }
}

/// If a paralysis is the top of a creature's effects when its ExecuteEffect ends, then the type's end shall
/// immediately resume the creature's animation, its look-at on again. [ExecuteEffectEnd 0x00747250 at
/// 0x007472A5..0x007472C9: SetAnimationPaused(false) 0x0069F590]
#[test]
fn an_effect_end_under_a_top_paralysis_resumes_the_animation() {
    // (case, the effects held, bottom first, whether resumed)
    let knockdown = EffectData {
        id: 2,
        kind: EFFECT_KNOCKDOWN,
        animation: 1,
        priority: PARALYZE_PRIORITY + 1,
        ..EffectData::default()
    };
    let cases = [
        ("a paralysis on top", vec![paralysis(1)], true),
        ("no effect", vec![], false),
        ("a paralysis under a knockdown", vec![paralysis(1), knockdown], false),
    ];
    for (case, effects, resumed) in cases {
        for status in RESULTS {
            let (mut w, _, c) = owner();
            for effect in effects.clone() {
                w.effects_mut(c).unwrap().push(effect);
            }
            w.command_ended(&crate::game::NoTables, c, &of(EXECUTE_EFFECT), status, false);
            let expected: &[(u32, bool)] = if resumed { &[(c, true)] } else { &[] };
            assert_eq!(
                crate::test_support::switches_written(&w),
                expected,
                "{case}, result {status}"
            );
        }
    }
}

/// A use-ability command whose int 0 is `ability`.
fn use_of(ability: i32) -> CommandData {
    CommandData {
        kind: USE_ABILITY,
        ints: vec![ability],
        ..CommandData::default()
    }
}

/// An item in `area` whose reservations (+0x6EC) are `held`.
fn reserved_item(w: &mut World, area: u32, held: Vec<u32>) -> u32 {
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
        base_item: 1,
        stack: 1,
        ..Default::default()
    });
    data.reservations = held;
    w.insert_part(item, data);
    item
}

/// When a creature's UseAbility ends with any result but 1, the use's end shall immediately have the ability take its
/// conjure visual off. [UseAbilityEnd 0x00746BA0: the result against 1 at 0x00746BE6, 0x00746C29]
#[test]
fn a_use_that_did_not_succeed_takes_its_conjure_off() {
    /// Fixture: an ability id.
    const ABILITY: i32 = 10_000;
    // (case, the command, the result, whether the conjure goes)
    let cases = [
        ("a use failing", use_of(ABILITY), FAILED, true),
        ("a use cleared", use_of(ABILITY), CLEARED, true),
        ("a use succeeding", use_of(ABILITY), SUCCESSFUL, false),
        (
            "another type failing",
            CommandData {
                ints: vec![ABILITY],
                ..of(WAIT)
            },
            FAILED,
            false,
        ),
    ];
    for (case, command, status, goes) in cases {
        let (mut w, _, c) = owner();
        w.command_ended(&crate::game::NoTables, c, &command, status, status != CLEARED);
        let expected: &[(u32, i32)] = if goes { &[(c, ABILITY)] } else { &[] };
        assert_eq!(failed_uses(&w), expected, "{case}");
    }
    // Through the queue: started, then failed in its step.
    let (mut w, _, c) = owner();
    failed(&mut w, c, use_of(ABILITY), FAILED);
    assert_eq!(failed_uses(&w), [(c, ABILITY)], "a started use failing");
}

/// The uses told as failed, each creature with its ability, in the order told.
fn failed_uses(w: &World) -> Vec<(u32, i32)> {
    w.told::<crate::game::cast::use_ability::FailedUse>()
        .into_iter()
        .map(|f| (f.creature, f.ability))
        .collect()
}

/// When a creature's item ability's UseAbility ends with any result but 1, the use's end shall immediately take the
/// creature off its item's reservations, the others kept in order. [UseAbilityEnd 0x00746BA0 at 0x00746CE2:
/// VectorRemoveValue]
#[test]
fn a_failed_item_use_lets_go_the_items_reservation() {
    // (case, the result, the reservations after: the user's place kept or not)
    const CASES: [(&str, i32, bool); 3] = [
        ("a failure lets go", FAILED, false),
        ("a clear lets go", CLEARED, false),
        ("a success keeps it", SUCCESSFUL, true),
    ];
    for (case, status, kept) in CASES {
        let (mut w, area, c) = owner();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        let item = reserved_item(&mut w, area, vec![a, c, b]);
        w.creature_data_mut(c).cast.item = item;
        w.command_completed(&crate::game::NoTables, c, &use_of(7), status, false);
        let expected = if kept { vec![a, c, b] } else { vec![a, b] };
        assert_eq!(w.item(item).unwrap().reservations, expected, "{case}");
    }
    // An owner that is no creature: its end goes straight to EndShared.
    let (mut w, area, _) = owner();
    let p = placeable(&mut w, area);
    let item = reserved_item(&mut w, area, vec![p]);
    w.command_completed(&crate::game::NoTables, p, &use_of(7), FAILED, false);
    assert!(failed_uses(&w).is_empty(), "no conjure for a placeable");
    assert_eq!(w.item(item).unwrap().reservations, [p], "its reservation kept");
    assert_eq!(
        previous_of(&mut w, p),
        (USE_ABILITY, vec![7]),
        "the shared end all the same"
    );
}

/// When a UseAbility of a party member out of combat ends, the use's end shall immediately clear the creature's attack
/// target, whatever the result. [UseAbilityEnd 0x00746BA0 at 0x00746D16..0x00746D32: the party byte +0xC95, the combat
/// data +0]
#[test]
fn a_party_members_use_out_of_combat_clears_its_target() {
    // (case, in the party, the combat state, whether the target is kept)
    const CASES: [(&str, bool, i32, bool); 3] = [
        ("a party member out of combat", true, 0, false),
        ("a party member in combat keeps it", true, 1, true),
        ("a creature outside the party keeps it", false, 0, true),
    ];
    for (case, party, combat, kept) in CASES {
        for status in [SUCCESSFUL, FAILED] {
            let (mut w, area, c) = owner();
            let target = creature(&mut w, area, 0, Vec3::ZERO);
            w.creature_data_mut(c).timers.party_byte = party;
            w.creature_data_mut(c)
                .combat
                .set_state(crate::game::combat::combat_data::CombatState::from_script(combat));
            w.creature_data_mut(c).combat.set_attack_target(Some(target));
            w.command_completed(&crate::game::NoTables, c, &use_of(7), status, false);
            let target_after = w.creature_data(c).combat.attack_target();
            assert_eq!(target_after, kept.then_some(target), "{case}, result {status}");
        }
    }
}

/// When a Drive starts, its start shall immediately store the movement mode as its int 2: 1 in combat or with the
/// weapons kept drawn, else 2. [GetMovementMode 0x00745250, from Drive's start (type 0x21) of Initialize 0x00747480]
#[test]
fn a_drives_start_stores_the_movement_mode() {
    // (case, the combat state, the weapons kept drawn, the mode)
    const CASES: [(&str, i32, bool, i32); 4] = [
        ("in combat", 1, false, 1),
        ("weapons kept drawn", 0, true, 1),
        ("neither", 0, false, 2),
        ("a combat state other than 1 is not combat", 2, false, 2),
    ];
    for (case, combat, drawn, expected) in CASES {
        let (mut w, _, c) = owner();
        w.creature_data_mut(c)
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::from_script(combat));
        w.creature_data_mut(c).combat.set_keeps_weapons_drawn(drawn);
        let mut command = of(DRIVE);
        crate::ai::drive::drive_start(&w, c, &mut command);
        assert_eq!(command.ints[crate::ai::drive::MOVEMENT_MODE], expected, "{case}");
    }
}

/// When the command handler reads the deathblow table (102), the command handler shall file a row only with all five of
/// its columns read. [Initialize 0x00747480: PUSH 0x66 at 0x00747AFB; Load 0x00A3B240, ReadRowColumns 0x00A3AEF0]
#[test]
fn the_deathblow_table_files_a_row_only_with_its_five_columns() {
    use crate::game::combat::attack::deathblow_start::TABLE_SYNC_DEATH;
    static COLUMNS: [&str; 5] = ["PiercingType", "Position", "Appearance", "WeaponWield", "Partsbased"];
    // Row 1 of the table holds 3 in each of `columns`.
    let deaths = |columns: &[&str]| {
        columns
            .iter()
            .fold(crate::test_support::TableRows::default(), |table, column| {
                table.int(TABLE_SYNC_DEATH, column, 1, 3)
            })
    };
    let read = |d: &crate::test_support::TableRows| {
        crate::game::combat::attack::combat_anim_table::read_row_columns(d, TABLE_SYNC_DEATH, 1, &COLUMNS)
    };
    assert_eq!(TABLE_SYNC_DEATH, 102);
    // (case, the columns the row has, what is filed)
    let cases: [(&str, &[&str], Option<[u32; 5]>); 2] = [
        ("all five", &COLUMNS, Some([3; 5])),
        ("no Partsbased", &COLUMNS[..4], None),
    ];
    for (case, columns, filed) in cases {
        assert_eq!(read(&deaths(columns)), filed.map(|f| f.to_vec()), "{case}");
    }
}
