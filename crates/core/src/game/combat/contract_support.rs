//! Shared combat contract fixtures and script harnesses.

mod aoe;
mod attack;
mod rings;

pub(crate) use aoe::*;
pub(crate) use attack::*;
pub(crate) use rings::*;

pub(crate) use crate::game::carrier::recorded::Recorded;
pub(crate) use crate::game::combat::aoe::{AoeData, AreaOfEffectApplied, ENTER, EXIT, HEARTBEAT, listed};
pub(crate) use crate::game::combat::attack::attack_record::Hand;
pub(crate) use crate::game::combat::attack::reach::MELEE_REACH;
pub(crate) use crate::game::combat::attack::swing::FLAG_SWING_DISABLED;
pub(crate) use crate::game::combat::attack::tests_support::{KIT, armed, command_result, impact};
pub(crate) use crate::game::combat::attack::{FAILED, RESULT_DEATHBLOW, RESULT_MISS};
pub(crate) use crate::game::combat::melee_ring::{
    RingFit, RingWalls, Walls, built_ring_centre, claimants, creatures_in_ring, melee_ring_place, melee_ring_spot,
    nearest_usable_ring, refresh_melee_ring,
};
pub(crate) use crate::game::commands::contract_tests::{FRAME_MS, Stage, on, open_body};
pub(crate) use crate::game::commands::{ATTACK, CLEARED, COMMAND_COMPLETE, SUCCESSFUL};
pub(crate) use crate::game::effects::EffectData;
pub(crate) use crate::game::effects::life::Notify;
pub(crate) use crate::game::swing::{ATTACK_SWING, NO_SPACE};
pub(crate) use crate::gui::GameMode;
pub(crate) use crate::math::{Vec2, Vec3};
pub(crate) use crate::scripting::commands::Functions;
pub(crate) use crate::scripting::commands::names::{
    CLEAR_ALL_COMMANDS, COMMAND_ATTACK, EFFECT_AREA_OF_EFFECT, ENGINE_APPLY_EFFECT_ON_OBJECT, GET_CURRENT_EVENT,
    GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_TARGET, GET_EVENT_TYPE, IS_IN_AOE, PRINT_INTEGER,
    PRINT_OBJECT, SET_ATTACK_DURATION, SET_ATTACK_RESULT,
};
pub(crate) use crate::scripting::event_types::{attack_impact, command_pending};
pub(crate) use crate::scripting::events::{EventData, Scripts};
pub(crate) use crate::scripting::machine::{Machine, Op, Script};
pub(crate) use crate::scripting::value::OBJECT_INVALID;
pub(crate) use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
pub(crate) use crate::test_support::call;
pub(crate) use crate::test_support::{ANY, Tables, set_health};
pub(crate) use crate::world::World;
pub(crate) use crate::world::state::object::ObjectType;
pub(crate) use std::sync::Arc;

/// The array of objects (`object[]`), the type GetCreaturesInAOE answers.
pub(crate) use crate::scripting::value::OBJECTS;

/// A script `caller` runs: `cells` pushed (the first on top), then `command` called on them; whether it ran to its
/// end (a command failing the script answers its error).
pub(crate) fn run_script(
    w: &mut World,
    caller: u32,
    command: u16,
    cells: &[Value],
) -> Result<(), crate::scripting::machine::Error> {
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: cells.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&script, &mut crate::scripting::delivery::functions(w))
}

/// A creature at `at` in an area of its own, the hero's, so the world's pass updates it.
pub(crate) fn in_area(w: &mut World, at: Vec3) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.place_mut(hero).unwrap().area = area;
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.standing_mut(c).unwrap().allegiance.group = 0;
    c
}

/// Another creature in `c`'s area, at `at`.
pub(crate) fn beside(w: &mut World, c: u32, at: Vec3) -> u32 {
    let area = w.place(c).unwrap().area;
    w.add(ObjectType::Creature, "e", "e", area, at)
}

/// The commands queued on `c`, as (kind, int 0).
pub(crate) fn queued(w: &World, c: u32) -> Vec<(i32, i32)> {
    let commands = &w.orders(c).unwrap().commands;
    commands
        .iter()
        .map(|q| (q.kind, q.ints.first().copied().unwrap_or(0)))
        .collect()
}

// The ground's rows: the short names a case row writes a point with, so that a row stays on one line.

/// The point (x, y, z), in the game's metres.
pub(crate) const fn xyz(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

/// The flat point (x, y), in the game's metres.
pub(crate) const fn xy(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
