//! The combat page's requirements (combat's first page: what a creature holds of a fight and how a blow or a cast
//! reaches the scripts, as the exe has it, GOG 1.05), each the description of the one test that checks it, a file a
//! mechanism under `contract_tests/`: the combat state, the combat record, the threat table, a shot's arrow, a
//! projectile's flight, the cast record and its events, and a deathblow's start and end. A test changes the creature as
//! a script does (the script commands), as the creature's update does (its threat and target steps), as a clip's events
//! do (the load, the fire, an ability's impact), as the projectile manager's update does, or as a command's start and
//! end do, and reads what a script, the host or the world is given. The attack's requirements (the page's properties 1
//! to 5 and 12) are `attack/contract_tests.rs`'s; the ground's (the melee rings, the area-of-effect object) are
//! `ground_contract_tests.rs`'s.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! 1. An ability projectile's ABILITY_CAST_IMPACT: the exe's creator is the projectile's own id
//!    (`QueueAbilityCastImpact` 0x007E722D); Paragon's ability projectile is no world object and gives the caster
//!    (`ability.rs`, `queue_ability_cast_impact`'s doc). Its requirement states every field but the creator.
//! 2. A wall's stop: the exe's wall hit writes no id, so the projectile's target becomes the float bits of the step's
//!    length (0x007E94AB); Paragon strikes no object and keeps the target (`projectile.rs`, `block_arrow`'s doc). The
//!    requirement states the results, not the target after.
//! 3. A projectile flown past 1000 m: the exe fades it over its cessation (state 4, `UpdateCessation` 0x007E6CB0) and
//!    cuts an arrived one's stay short (state 3, `UpdateImpactTimer` 0x007E6C60); Paragon's manager removes it at once
//!    (`Flying::flown_too_far`'s doc). No script hears either; the requirement states that it ends with no impact.
//! 4. A held projectile whose owner's model has no hold node: the exe launches it from the place and turn it was made
//!    with (0x007E818F, `AttachToHoldNode` 0x007E705D), which Paragon does not keep (`Flying::held_in`'s doc).
//! 5. The combat page's property 11 says a save holds no threat; no test of the save writer is the combat area's: it is
//!    the saves' page's to state.
//! 6. The page's part 7 says a new creature's hand record is {result 0, target -1, effect 0} where the exe's is {0, -1,
//!    -1} (0x00697220, `Hand::default`); the attack's records are the attack's requirements'
//!    (`attack/contract_tests.rs`).

use crate::game::combat::tests::call;
use crate::math::Vec3;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A creature at `at` in an area of its own, the hero's, so the world's pass updates it.
pub(super) fn in_area(w: &mut World, at: Vec3) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.get_mut(hero).unwrap().area = area;
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.get_mut(c).unwrap().state.insert("group", 0);
    c
}

/// Another creature in `c`'s area, at `at`.
pub(super) fn beside(w: &mut World, c: u32, at: Vec3) -> u32 {
    let area = w.get(c).unwrap().area;
    w.add(ObjectType::Creature, "e", "e", area, at)
}

/// The commands queued on `c`, as (kind, int 0).
pub(super) fn queued(w: &World, c: u32) -> Vec<(i32, i32)> {
    let commands = &w.get(c).unwrap().commands;
    commands
        .iter()
        .map(|q| (q.kind, q.ints.first().copied().unwrap_or(0)))
        .collect()
}

mod cast;
mod deathblow;
mod flight;
mod record;
mod shot;
mod state;
mod threat;
