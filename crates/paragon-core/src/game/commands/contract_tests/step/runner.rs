use super::*;
use crate::game::carry_out::SubActionList;
use crate::game::carry_out::sub_actions::{Answer, DrawOn, Entry, Runs, SubAction, run_current_command};
use crate::game::cast::use_ability::Casting;
use crate::game::commands::{JUMP_TO_OBJECT, USE_OBJECT};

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
                self.world.clear_current_command(&NoTables, self.object, true, false);
            }
            Some(During::CarrierDone) => self.world.complete(&NoTables, self.object, SUCCESSFUL),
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
    #[rustfmt::skip]
    let cases = [
        Case("a step of no time runs nothing",
            vec![wait_step(0, 0), draw_step()], vec![Done, Done], 0, vec![], vec![36, 48], Done),
        Case("one going on stays and nothing behind it runs",
            vec![wait_step(500, 500), draw_step()], vec![GoingOn], 100, vec![(36, 100)], vec![36, 48], GoingOn),
        Case("an untimed one has no time counted",
            vec![wait_step(500, 0)], vec![GoingOn], 100, vec![(36, 0)], vec![36], GoingOn),
        Case("a timed one is counted never past its length",
            vec![nearly_out(450)], vec![GoingOn], 100, vec![(36, 500)], vec![36], GoingOn),
        Case("a done one leaves, the next runs with the time it left",
            vec![nearly_out(450), draw_step()], vec![Done, GoingOn], 100, vec![(36, 500), (48, 0)], vec![48], GoingOn),
        Case("a done one that took the whole step leaves the next",
            vec![nearly_out(400), draw_step()], vec![Done, GoingOn], 100, vec![(36, 500)], vec![48], Done),
        Case("the last one done empties the list", vec![wait_step(0, 0)], vec![Done], 100, vec![(36, 0)], vec![], Done),
        Case("a failure is answered at once",
            vec![wait_step(0, 0), draw_step()], vec![Failed(-1)], 100, vec![(36, 0)], vec![48], Failed(-1)),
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

/// RunCurrentCommand (0x0073CB60) spends start delay independently of elapsed time.
#[test]
fn a_loaded_delay_ages_before_its_handler_runs_and_survives_a_resave() {
    use crate::game::carry_out::sub_actions::loaded;
    use crate::game::commands::{SUBACTION_WAIT, Subaction};
    let command = CommandData {
        kind: WAIT,
        ..Default::default()
    };
    let record = Subaction {
        kind: SUBACTION_WAIT,
        delay_ms: 150,
        elapsed_ms: 25,
        length_ms: 500,
        last_ms: 15,
        ..Default::default()
    };
    let mut s = scripted(loaded(&command, vec![record]), vec![Answer::GoingOn]);
    let object = s.object;
    run_current_command(&mut s, object, 50);
    assert!(s.ran.is_empty());
    let saved = s.world.orders(object).unwrap().sub_actions.saved(&command);
    assert_eq!(
        (saved[0].delay_ms, saved[0].elapsed_ms, saved[0].last_ms),
        (100, 25, 15)
    );
    run_current_command(&mut s, object, 125);
    assert_eq!(s.ran, [(SUBACTION_WAIT, 50)]);
}

#[test]
fn queued_delays_age_while_the_front_step_is_running() {
    let mut later = wait_step(500, 500);
    later.record.delay_ms = 120;
    let mut s = scripted(
        vec![nearly_out(350), later],
        vec![Answer::GoingOn, Answer::Done, Answer::GoingOn],
    );
    let object = s.object;
    run_current_command(&mut s, object, 100);
    run_current_command(&mut s, object, 100);
    assert_eq!(s.ran, [(36, 450), (36, 500), (36, 50)]);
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
        running.take_ready(&mut 0, 1).is_some_and(|(_, e)| e.uninterruptible),
        "the draw is running"
    );
    #[rustfmt::skip]
    let cases = [
        ("an empty list gives way", SubActionList::default(), true),
        ("a front that gives way", SubActionList::of(vec![wait_step(0, 0), draw_step()]), true),
        ("a front that does not", SubActionList::of(vec![draw_step(), wait_step(0, 0)]), false),
        ("a running one that does not, one that does behind it", running, false),
    ];
    for (name, list, gives_way) in cases {
        assert_eq!(list.front_gives_way(), gives_way, "{name}");
    } // An ExecuteEffect's pose gives way: the effect ends as cleared; a static one is no candidate of the soft clear.
    for is_static in [false, true] {
        let (mut w, _, c) = owner();
        begin(
            &mut w,
            c,
            CommandData {
                is_static,
                ..of(EXECUTE_EFFECT)
            },
        );
        let _ = completes(&mut w, c);
        assert_eq!(
            w.clear_current_command(&NoTables, c, false, false),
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
    #[rustfmt::skip]
    let cases: [(&str, CommandData, Vec<(u32, bool)>); 16] = [
        ("a wait", with(WAIT, vec![500]), vec![(36, false)]),
        ("a sheathing: its wait, then the draw", with(SHEATHING, vec![1, 500]), vec![(36, false), (48, true)]),
        ("a move to a location: delay, walk, turn", of(MOVE_TO_LOCATION), vec![(36, false), (14, false), (42, false)]),
        ("a turn", of(TURN), vec![(42, false)]),
        ("a use: its walk and the use", toward(USE_OBJECT, other), vec![(4, false), (21, false)]),
        ("a move to a creature", toward(MOVE_TO_OBJECT, other), vec![(15, false)]),
        ("a talk to a listener not there", toward(START_CONVERSATION, OBJECT_INVALID), vec![(12, false)]),
        ("an attack, whose steps its start adds in the step", of(ATTACK), vec![]),
        ("a weapon switch with nothing drawn", of(SWITCH_WEAPON_SETS), vec![(22, true)]),
        ("an equip", of(EQUIP_ITEM), vec![]),
        ("a script's play keeps its byte", with(PLAY_ANIMATION, vec![5, 0, 0, 1]), vec![(37, true)]),
        ("a flight", of(FLY), vec![(47, false)]),
        ("a jump to an object", toward(JUMP_TO_OBJECT, other), vec![(32, false)]),
        ("a jump to a location", of(JUMP_TO_LOCATION), vec![(33, false)]),
        ("an effect's pose", of(EXECUTE_EFFECT), vec![(51, false)]),
        ("a deathblow, whose cast its start adds with the body", toward(DEATHBLOW, other), vec![]),
    ];
    for (name, command, expected) in cases {
        let steps: Vec<(u32, bool)> = started(&world, &NoTables, hero, &command)
            .iter()
            .map(|e| (e.action.number(), e.uninterruptible))
            .collect();
        assert_eq!(steps, expected, "{name}");
    }
}

fn test_casting() -> Casting {
    Casting {
        command: 1,
        ability: 3,
        target: 7,
        point: Vec3::ZERO,
        vector: Vec3::ZERO,
        item: OBJECT_INVALID,
        row: crate::game::combat::ability::AbilityRow::default(),
        reach: Some(1.0),
        melee: true,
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
        turning: false,
        aim_fire: false,
        timeout: None,
        phase: crate::game::cast::use_ability::CastPhase::Approach,
        load: None,
        shot: None,
        away: 0.0,
    }
}

/// Conjure (0x007A66A0) finishes when the actor has spent the full duration,
/// even when adding 50 ms to the frame clock loses a fraction of a millisecond.
#[test]
fn a_conjure_ends_on_the_last_granted_millisecond() {
    let (mut stage, c) = alone();
    begin(&mut stage.w, c, of(crate::game::commands::USE_ABILITY));
    let mut casting = test_casting();
    casting.row.conjure_anim = 40;
    casting.conjure = 1.2;
    let [conjure, _] = UseAbility::queued_by_pending(casting);
    stage.w.orders_mut(c).unwrap().sub_actions = SubActionList::of(vec![conjure]);
    stage.frame(50.0);
    for _ in 0..23 {
        stage.frame(50.0);
    }
    let front = &stage.w.orders(c).unwrap().sub_actions.entries()[0];
    assert_eq!((front.spent_ms, front.length_ms), (1150, 1200));
    stage.frame(50.0);
    assert!(stage.w.orders(c).unwrap().sub_actions.is_empty());
}

/// When a UseAbility starts, its start shall put its approach, turn and pending step on the list giving way to a soft
/// clear, and its pending step the conjure and the cast not giving way. [UseAbilityStart 0x00743F50; UseAbilityPending
/// 0x007A83F0: AddSubAction(7, .., 0, 1, 0), AddSubAction(8, .., 0, 1, 0)]
#[test]
fn a_use_gives_way_to_a_soft_clear_until_its_conjure() {
    let casting = test_casting();
    let bytes = |steps: &[Entry]| -> Vec<(u32, bool)> {
        steps.iter().map(|e| (e.action.number(), e.uninterruptible)).collect()
    };
    let start = |casting: Casting| -> Vec<Entry> {
        crate::game::carry_out::use_approach(&casting)
            .map(Entry::giving_way)
            .into_iter()
            .chain(UseAbility::started(casting))
            .collect()
    };
    assert_eq!(
        bytes(&start(casting.clone())),
        [(4, false), (39, false), (50, false)],
        "the start's"
    );
    assert_eq!(
        bytes(&UseAbility::queued_by_pending(casting.clone())),
        [(7, true), (8, true)],
        "the pending step's"
    );
    let mut unread = casting.clone();
    unread.row.conjure_unread = true;
    assert_eq!(
        bytes(&start(unread)),
        [(4, false), (39, false)],
        "no pending step without a conjure column"
    );
    assert!(SubActionList::of(start(casting.clone())).front_gives_way());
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
    #[rustfmt::skip]
    const CASES: [(&str, f32, usize); 2] = [
        ("steps of 300 ms: the wait runs out 200 ms into the third", 300.0, 3),
        ("steps of 250 ms: the wait takes the whole third, the draw at the fourth", 250.0, 4),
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
