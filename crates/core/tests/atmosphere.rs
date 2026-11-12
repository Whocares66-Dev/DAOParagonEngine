//! The atmosphere commands (`ScriptCommand::SETATMOSPHERE` 0x00664A10, `SETATMOSPHERE_RGB` 0x00664D60, `RESETATMOSPHERE`
//! 0x00664E80): the controlled creature's area is looked up before anything else.

mod common;

use paragon_core::script_commands::{RESET_ATMOSPHERE, SET_ATMOSPHERE, SET_ATMOSPHERE_RGB};
use std::sync::Arc;

use common::world;
use paragon_core::Value::{Float as F, Int as I};
use paragon_core::{Functions, Machine, Op, Script, Value, World};

/// A script command run by the hero, its result kept.
fn run(w: &mut World, command: u16, args: &[Value]) -> Result<(), String> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = w.hero();
    machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string())
}

/// With no controlled area the handlers return 0 before the id is examined (JZ at 0x00664A59, 0x00664DD1); with one, an id
/// with no slot fails the script (-640).
#[test]
fn set_atmosphere_0x00664a10_tests_the_area_before_the_parameter() {
    let (mut w, _area) = world();
    w.party_state.selection.clear(); // nobody controlled: no area
    assert!(
        run(&mut w, SET_ATMOSPHERE, &[I(8), F(1.0)]).is_ok(),
        "no area: a bad id returns"
    );
    assert!(
        run(&mut w, SET_ATMOSPHERE_RGB, &[I(5), F(1.0), F(1.0), F(1.0)]).is_ok(),
        "no area: a bad id returns"
    );
    assert!(w.interface.atmosphere.is_empty());
    let hero = w.hero();
    w.party_state.selection = vec![hero];
    assert!(run(&mut w, SET_ATMOSPHERE, &[I(8), F(1.0)]).is_err());
    assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[I(5), F(1.0), F(1.0), F(1.0)]).is_err());
    assert!(run(&mut w, SET_ATMOSPHERE, &[I(3), F(1.0)]).is_ok());
    assert_eq!(w.interface.atmosphere.len(), 1);
}

/// ResetAtmosphere does nothing without a controlled area (JZ at 0x00664E94), and clears the sets with one.
#[test]
fn reset_atmosphere_0x00664e80_needs_an_area() {
    let (mut w, _area) = world();
    let hero = w.hero();
    run(&mut w, SET_ATMOSPHERE, &[I(3), F(1.0)]).unwrap();
    w.party_state.selection.clear(); // nobody controlled: no area
    run(&mut w, RESET_ATMOSPHERE, &[]).unwrap();
    assert_eq!(w.interface.atmosphere.len(), 1, "kept: no area, nothing reset");
    w.party_state.selection = vec![hero];
    run(&mut w, RESET_ATMOSPHERE, &[]).unwrap();
    assert!(w.interface.atmosphere.is_empty());
}
