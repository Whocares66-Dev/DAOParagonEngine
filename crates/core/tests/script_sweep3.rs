//! Contracts of the Scripting sweep's third batch (scr-7): script commands' optional arguments, the nearest-objects walk, the
//! perceived list's filter and the script machine's run, through the public API.

mod common;

use common::{call, creature, world};
use paragon_core::Value::{Float as F, Int as I, Object as O};
use paragon_core::script_commands::PRINT_FLOAT;
use paragon_core::{Host, Machine, OBJECT_INVALID, Op, SavedState, Script, Value, World};
use std::sync::Arc;

/// `BeginTrainingStep` (0x00663760, command 843): the event argument is popped only for more than 2 arguments
/// (`006637a2 JLE`), else it is 0, so a call with the step and the event alone leaves the stack as it found it.
#[test]
fn begin_training_step_0x00663760_pops_its_third_argument_only_for_three() {
    let (mut w, _) = world();
    let hero = w.hero();
    assert_eq!(call(&mut w, hero, 843, &[I(4), I(7)]), []);
    let waiting = w.interface.tutorials.waiting.unwrap();
    assert_eq!((waiting.step, waiting.kind, waiting.event), (4, 7, None));
    call(&mut w, hero, 843, &[I(4), I(7), I(9)]);
    assert_eq!(w.interface.tutorials.waiting.unwrap().event, Some(9));
}

/// `HighlightGuiElement` (0x00663D30, command 848): the argument is popped only for more than 1 argument (`00663d5e JLE`),
/// else it is 0.
#[test]
fn highlight_gui_element_0x00663d30_pops_its_argument_only_for_two() {
    let (mut w, _) = world();
    let hero = w.hero();
    assert_eq!(call(&mut w, hero, 848, &[I(2)]), []);
    assert_eq!(w.interface.gui_highlights[2], Some(0));
    call(&mut w, hero, 848, &[I(3), I(5)]);
    assert_eq!(w.interface.gui_highlights[3], Some(5));
}

/// `SetGameCompletionPercentage` (0x00663CD0, the call at 0x00663D18 into 0x0073BF80): a NaN becomes 0, not 100.
#[test]
fn set_game_completion_percentage_0x00663d18_makes_nan_zero() {
    let (mut w, _) = world();
    let hero = w.hero();
    call(&mut w, hero, 844, &[F(f32::NAN)]);
    assert_eq!(w.interface.completion, 0.0);
    call(&mut w, hero, 844, &[F(250.0)]);
    assert_eq!(w.interface.completion, 100.0);
}

/// `GetNearestObjects` (0x006849C0, command 433): objects at one distance come back in the scan's order, the list sorted by
/// x walked outward from the source +1, -1, +2 ... and a tie going after the equal (0x00684D2F), not by id. The list's own order
/// puts an object that joined later before an equal x (`FindObjectIndexByX` 0x0067CD00, 0x0067CD83), so the hero (inactive, in
/// the list all the same, which joined first and stands at x 0) follows the source and the walk's first step is onto it.
#[test]
fn get_nearest_objects_0x00684d2f_orders_ties_by_the_walk() {
    let (mut w, area) = world();
    let hero = w.hero();
    let left = creature(&mut w, area, 0, [-1.0, 0.0, 0.0]); // the lower id, the lower x
    let source = creature(&mut w, area, 0, [0.0, 0.0, 0.0]);
    let right = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    let found = call(&mut w, hero, 433, &[O(source), I(-1), I(5), I(0), I(0), I(0)]);
    let [Value::Array(_, ids)] = &found[..] else {
        panic!("{found:?}")
    };
    assert_eq!(ids, &[O(left), O(right)]);
    // 0x00671828: the caller keeps the first `count`.
    let found = call(&mut w, hero, 433, &[O(source), I(-1), I(1), I(0), I(0), I(0)]);
    let [Value::Array(_, ids)] = &found[..] else {
        panic!("{found:?}")
    };
    assert_eq!(ids, &[O(left)]);
}

/// `GetNearestObjects` (0x006849C0, 0x00684AEE): a source that is not in the area's list gives an empty result.
#[test]
fn get_nearest_objects_0x00684aee_needs_the_source_in_the_area() {
    let (mut w, area) = world();
    let hero = w.hero();
    creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    let found = call(&mut w, hero, 433, &[O(OBJECT_INVALID), I(-1), I(5), I(0), I(0), I(0)]);
    let [Value::Array(_, ids)] = &found[..] else {
        panic!("{found:?}")
    };
    assert!(ids.is_empty());
}

/// `ForScript_GetPerceivedCreatureList` (0x006B3330, command 169): a filter other than 0 and 1 answers nothing (0x006B33C4),
/// and every id of the set is pushed, one the world no longer has too (0x006B33CD).
#[test]
fn get_perceived_creature_list_0x006b33c4_takes_only_filters_0_and_1() {
    let (mut w, area) = world();
    let hero = w.hero();
    let seer = creature(&mut w, area, 0, [0.0; 3]);
    let seen = creature(&mut w, area, 0, [2.0, 0.0, 0.0]);
    let gone = 0x7777;
    w.get_mut(seer).unwrap().creature.perceived = vec![gone, seen];
    let list = |w: &mut World, filter| match &call(w, hero, 169, &[O(seer), I(filter)])[..] {
        [Value::Array(_, ids)] => ids.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(list(&mut w, 0), [O(seen), O(gone)]);
    assert_eq!(list(&mut w, 2), []);
    assert_eq!(list(&mut w, -1), []);
}

/// A host with no commands that takes every delay, for the machine's settling after a run.
#[derive(Default)]
struct Plain;

impl Host for Plain {
    fn call(&mut self, _: &mut Machine, command: u16, _: u8) -> Result<(), String> {
        Err(format!("command {command}"))
    }
    fn wait_for(&mut self, _: f32, _: SavedState) -> Result<(), String> {
        Ok(())
    }
}

fn run(ops: Vec<Op>) -> (Result<(), paragon_core::Error>, Vec<Value>) {
    let mut machine = Machine::default();
    let mut host = Plain;
    let result = machine.run(&Arc::new(Script::assemble("t", ops)), &mut host);
    (result, machine.stack().to_vec())
}

/// `RunLoadedScript` (0x00A31D00, 0x00A31DFA): a run that failed leaves the stack at its size when the run began.
#[test]
fn run_loaded_script_0x00a31dfa_cuts_the_stack_of_a_failed_run() {
    let (result, stack) = run(vec![
        Op::Const(Value::Int(7)),
        Op::Action {
            command: PRINT_FLOAT,
            args: 0,
        },
        Op::Retn,
    ]);
    assert!(result.is_err());
    assert!(stack.is_empty());
    // A run that went well keeps what it left: the answer.
    let (result, stack) = run(vec![Op::Const(Value::Int(7)), Op::Retn]);
    assert!(result.is_ok());
    assert_eq!(stack, [Value::Int(7)]);
}

/// `RunLoadedScript` (0x00A31D00, 0x00A31DB9): the depth it compares is the call depth (JSR and RETN, 0x00A30A6E and 0x00A30A26),
/// not the base pointer SAVEBP moves, so a run that saves a base pointer and returns is balanced and keeps its stack.
#[test]
fn run_loaded_script_0x00a31db9_balance_is_the_call_depth() {
    let (result, stack) = run(vec![Op::SaveBp, Op::Retn]);
    assert!(result.is_ok());
    assert_eq!(stack, [Value::Int(0)]);
}

/// `RunLoadedScript` (0x00A31D00, 0x00A31E2C): after a delay the implementer took (the byte at +0x1758 cleared, 0x00A31AF4)
/// the stack goes back to its starting size.
#[test]
fn run_loaded_script_0x00a31e2c_cuts_the_stack_after_a_delay() {
    let (result, stack) = run(vec![
        Op::Const(Value::Int(7)),
        Op::StoreState {
            resume: 10,
            bp: 0,
            sp: 0,
        },
        Op::Const(Value::Float(1.0)),
        Op::WaitFor,
        Op::Retn,
    ]);
    assert!(result.is_ok());
    assert!(stack.is_empty());
}

/// `GetNearestObjectsToLocation` (0x00684DD0): the walk's offsets go 1, -1, -2, 2, 3 ... from the index where X falls (that
/// index itself never visited); the object that trips a side's stop rule is still inserted, and the side's end then skips the
/// offset the other side was owed (0x006850A0-0x006850CA), so more than `count` come back.
#[test]
fn get_nearest_objects_to_location_0x00684dd0_walks_one_minus_one_minus_two_and_inserts_the_stopper() {
    use paragon_core::area_index::{Spatial, nearest_objects};
    let sorted: Vec<u32> = (0..10).collect();
    let info = |id: u32| {
        Some(Spatial {
            kind: 1,
            pos: [id as f32, 0.0, 0.0],
        })
    };
    let x_of = |id: u32| Some(id as f32);
    // X 4.5 falls at index 5: offset 1 is id 6, -1 is id 4, -2 is id 3 (stopper on the left), then 3 skips id 7 for id 8.
    let got = nearest_objects(&sorted, [4.5, 0.0, 0.0], 1, 1, info, x_of);
    assert_eq!(got, [4, 6, 3, 8]);
    // A kind the mask lacks is stepped past without tripping the stop rule.
    let got = nearest_objects(&sorted, [4.5, 0.0, 0.0], 2, 1, info, x_of);
    assert!(got.is_empty());
}

/// `SetPlotActionCooldown` (0x00665B20, command 861): the script name is popped only for more than four arguments
/// (`00665bbd CMP argc,5`), so a call of four leaves the stack as it found it, where a fifth pop would run it dry.
#[test]
fn set_plot_action_cooldown_0x00665b20_pops_its_script_only_for_five() {
    let (mut w, _) = world();
    let hero = w.hero();
    assert_eq!(call(&mut w, hero, 861, &[I(1), F(5.0), I(0), O(hero)]), []);
    assert_eq!(
        call(
            &mut w,
            hero,
            861,
            &[I(1), F(5.0), I(0), O(hero), Value::String("s".into())]
        ),
        []
    );
}
