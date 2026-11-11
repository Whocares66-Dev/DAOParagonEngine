//! `CCParty::AddToPool` (0x0063A020): what joining the pool does to the party's names.

mod common;

use common::world;
use paragon_core::{ObjectType, set_follower_state};

/// A creature tagged gen00fl_dog gives the party's dog name its own name (0x0063A172); another creature does not.
#[test]
fn add_to_pool_0x0063a020_copies_the_dogs_name() {
    let (mut w, area) = world();
    let other = w.add(ObjectType::Creature, "gen00fl_alistair", "x", area, [0.0; 3]);
    w.get_mut(other).unwrap().strings.insert("name", "Alistair".to_string());
    set_follower_state(&mut w, other, 2);
    assert_eq!(w.party_state.names.dog, "");
    let dog = w.add(ObjectType::Creature, "gen00fl_dog", "x", area, [0.0; 3]);
    w.get_mut(dog).unwrap().strings.insert("name", "Barkspawn".to_string());
    set_follower_state(&mut w, dog, 2);
    assert_eq!(w.party_state.names.dog, "Barkspawn");
}
