mod approval;
mod formation;
mod membership;
mod non_party;
mod party_commands;
mod state;

use crate::game::party::membership::get_party;
use crate::math::Vec3;
use crate::scripting::contract_tests::{Ran, call_counted};
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `command` run by the hero over `cells` (the first on top) with `args` arguments.
fn run(w: &mut World, command: u16, args: u8, cells: &[Value]) -> Ran {
    let hero = w.hero();
    call_counted(w, hero, command, args, cells)
}

/// The client's party destroyed: the handlers' `get_party` answers none.
fn without_party(w: &mut World) {
    let party = w.party();
    w.destroy(party);
    assert_eq!(get_party(w), None);
}

/// A creature of the module, outside the pool.
fn newcomer(w: &mut World, tag: &str) -> u32 {
    w.add(ObjectType::Creature, tag, "", w.module(), Vec3::ZERO)
}
