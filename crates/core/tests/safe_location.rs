//! The contracts of the script command GETSAFELOCATION (`ScriptCommand::GETSAFELOCATION` 0x0065B0D0) over
//! `CCArea::GetSafeLocation` 0x0073E370, through core's public API alone (#440, confirmed in the running game).
//!
//! The handler copies the search's `out` into the script's location only when the search answered 0 (`test eax, eax; jnz`
//! at 0x0065B1FD), so a script sees the opposite of what it asks. The grid itself is the host's: the rule that
//! `ISLOCATIONSAFE`'s first test, `Grid::CircleClear` 0x00A46FC0, reads a far off-grid point as clear is pinned over a real
//! grid in the host (`walkgrid.rs`, `a_location_far_off_the_grid_is_safe_and_its_cells_are_read_at_the_base`).

mod common;

use common::world;
use paragon_core::script_commands::{
    GET_POSITION_FROM_LOCATION, GET_SAFE_LOCATION, IS_LOCATION_SAFE, LOCATION as LOCATION_COMMAND,
};
use paragon_core::{Data, Functions, Machine, Op, SafeProbe, SafeSearch, Script, Value, World};
use std::sync::Arc;

/// A host whose search answers `search`, and asserts the call is the handler's: reach 20.0 (0x00AE72FC), the throw-away
/// mover's radius 0.5 (`SetRadius(0.5, -1)`) as the probe's half, creatureCheck 0 (no discs), no mover to except.
struct Search(SafeSearch);

impl Data for Search {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn safe_search(&self, _: [f32; 3], reach: f32, probe: &SafeProbe) -> Option<SafeSearch> {
        assert_eq!(reach, 20.0);
        assert_eq!(probe.half, 0.5);
        assert!(probe.discs.is_empty());
        Some(self.0)
    }
}

/// GetPositionFromLocation(GetSafeLocation(Location(area, at, 0))) as a script runs it, the host answering `host`.
fn get_safe_location(w: &mut World, area: u32, at: [f32; 3], host: &dyn Data) -> [f32; 3] {
    let mut ops: Vec<Op> = [0.0, at[0], at[1], at[2]].map(|f| Op::Const(Value::Float(f))).into();
    ops.push(Op::Const(Value::Object(area)));
    ops.push(Op::Action {
        command: LOCATION_COMMAND,
        args: 3,
    });
    ops.push(Op::Action {
        command: GET_SAFE_LOCATION,
        args: 1,
    });
    ops.push(Op::Action {
        command: GET_POSITION_FROM_LOCATION,
        args: 1,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = w.hero();
    let mut f = Functions::new(w);
    f.data = Some(host);
    machine.run(&script, &mut f).unwrap();
    match machine.stack() {
        [Value::Float(x), Value::Float(y), Value::Float(z)] => [*x, *y, *z],
        s => panic!("{s:?}"),
    }
}

/// 0x0065B1FD: the found spot is discarded. A point that is safe (answer 1) and a blocked one with a safe spot nearby
/// (answer 1) come back as they went in, not moved and not snapped.
#[test]
fn get_safe_location_0x0065b0d0_gives_back_the_input_when_the_search_finds() {
    let (mut w, area) = world();
    let at = [45.59, 146.49, -14.43];
    for found in [at, [45.59, 149.49, 7.01]] {
        assert_eq!(
            get_safe_location(&mut w, area, at, &Search(SafeSearch::Found(found))),
            at
        );
    }
}

/// 0x0065B1FD taken (answer 0): the search's `out` is the script's result. The search that stopped at the point (blocked
/// by geometry, 0x0073E496) wrote the point with its z on the ground; the search that found nothing wrote nothing
/// (0x0073E750), so the handler's zeroed vector comes back, whatever the point was.
#[test]
fn get_safe_location_0x0065b0d0_gives_back_the_searchs_out_on_an_answer_of_zero() {
    let (mut w, area) = world();
    let at = [54.59, 152.49, -14.43];
    let stopped = [54.59, 152.49, 7.01];
    assert_eq!(
        get_safe_location(&mut w, area, at, &Search(SafeSearch::Stopped(stopped))),
        stopped
    );
    assert_eq!(
        get_safe_location(&mut w, area, at, &Search(SafeSearch::Nothing)),
        [0.0; 3]
    );
}

/// 0x0065B0D0 (`GetAreaById` of the location's area answering 0 skips the search): a location in no area comes back as it was.
#[test]
fn get_safe_location_0x0065b0d0_leaves_a_location_in_no_area_as_it_was() {
    let (mut w, _) = world();
    let at = [1.0, 2.0, 3.0];
    let nowhere = paragon_core::OBJECT_INVALID;
    assert_eq!(get_safe_location(&mut w, nowhere, at, &Search(SafeSearch::Nothing)), at);
}

/// `MovementPath::IsFree` 0x00A62A90 answers clear when the path has no grid (`test edx, edx; mov al, 1; jz` at
/// 0x00A62A9C-0x00A62AA0), before `CircleClear` is reached; ISLOCATIONSAFE (0x0065AF40 over `IsLocationSafe` 0x0073DE70)
/// then goes on to its ray, so with no grid and nothing on the ray a location, however far off, is safe.
#[test]
fn is_location_safe_0x0065af40_takes_no_grid_as_clear_through_is_free() {
    let (mut w, area) = world();
    for at in [[1000.0, 1000.0, 0.0], [-500.0, 143.0, -14.0]] {
        let mut ops: Vec<Op> = [0.0, at[0], at[1], at[2]].map(|f| Op::Const(Value::Float(f))).into();
        ops.push(Op::Const(Value::Object(area)));
        ops.extend([
            Op::Action {
                command: LOCATION_COMMAND,
                args: 3,
            },
            Op::Action {
                command: IS_LOCATION_SAFE,
                args: 1,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        assert_eq!(machine.stack(), [Value::Int(1)], "{at:?}");
    }
}
