//! The command chain's requirements: the owner's step (`CCObject::StepCommands` 0x0073D320: a finished command ended at
//! its head, the queue's head started, the list run), the runner over the sub-actions (`RunCurrentCommand` 0x0073CB60),
//! a command's end (`CSCommandHandler::End` 0x00742190: the type's end handler, then `Commands::EndShared` 0x00746900)
//! and the COMMAND_COMPLETE the owner's script is given (`Commands::SendCommandComplete` 0x00743DD0).

use super::*;
use crate::game::NoTables;
use crate::game::carry_out::sub_actions::started;
use crate::game::cast::use_ability::UseAbility;
use crate::game::combat::CastRecord;
use crate::game::combat::attack::{FAILED, TARGET_DESTROYED};
use crate::game::commands::{DEATHBLOW, DRIVE, EXECUTE_EFFECT, FLY, UNEQUIP_ITEM};
use crate::test_support::call;

mod ability_end;
mod command_complete;
mod lifecycle;
mod movement_and_animation_end;
mod runner;
mod shared_end;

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

/// A command of `kind` with its signal clear: its end sends no COMMAND_COMPLETE.
fn quiet(kind: i32) -> CommandData {
    CommandData {
        silent: true,
        ..of(kind)
    }
}

/// A wait of `seconds`, its float telling it apart from the others queued.
fn wait_of(seconds: f32) -> CommandData {
    CommandData {
        kind: WAIT,
        ints: vec![(seconds * 1000.0) as i32],
        ..CommandData::default()
    }
}

/// The COMMAND_COMPLETEs given to `o` since the last look, delivered now or queued: (type, result).
pub(super) fn completes(w: &mut World, o: u32) -> Vec<(i32, i32)> {
    std::iter::from_fn(|| w.next_given_to())
        .filter(|(to, q)| *to == o && q.event.kind == COMMAND_COMPLETE)
        .map(|(_, q)| (q.event.data.ints()[0], q.event.data.ints()[1]))
        .collect()
}

/// `o` running `command`: queued and started.
fn begin(w: &mut World, o: u32, command: CommandData) {
    w.add_command(o, command);
    w.start_next(o, &NoTables);
}

/// `o` running `command`, ended in its step with `result` (the step's failure, `ClearCurrentCommand(result, 1, 1, 0)`
/// at 0x0073D436).
fn failed(w: &mut World, o: u32, command: CommandData, result: i32) {
    begin(w, o, command);
    w.complete(&NoTables, o, result);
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
