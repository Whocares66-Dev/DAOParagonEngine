//! A pooled creature taken for a created object (`CCCreature::ResetPooledCreature` 0x006AB900, from `CCArea::CreateObject`
//! and the CREATEOBJECT handler).

mod common;

use common::world;
use paragon_core::{Functions, Location, ObjectType};

/// A pool of one parked creature of team 2 in the hero's area, the hero its controlled creature.
fn pooled_world() -> (paragon_core::World, u32, u32) {
    let (mut w, area) = world();
    let hero = w.hero();
    paragon_core::select(&mut paragon_core::Functions::new(&mut w), hero, false);
    let id = w.add(
        ObjectType::Creature,
        "pool_hurlock0",
        "hurlock",
        area,
        [65505.0, 65505.0, 0.0],
    );
    w.get_mut(id).unwrap().active = false;
    w.ensure_pool_ref(id, "hurlock.utc");
    w.add_pooled_object(area, id);
    (w, area, id)
}

fn here(area: u32) -> Location {
    Location {
        area,
        position: [3.0, 4.0, 0.0],
        facing: 90.0,
        orientation: None,
    }
}

/// The reset's end (0x006ABA30) is slot 0xB0, `Play(1, 1.0, -1.0, 1)`, whatever the reset did: each run asks the host for the
/// idle row on the creature (a pooled creature's creation runs the reset twice, in `CCArea::CreateObject` and in the CREATEOBJECT handler).
#[test]
fn reset_pooled_creature_plays_the_idle_row_0x006aba30() {
    let (mut w, area, id) = pooled_world();
    let mut f = Functions::new(&mut w);
    assert_eq!(f.create_object(32, "hurlock.utc", here(area), "", true, 0), id);
    assert_eq!(f.world.idle_plays, [id, id]);
}

/// The reset puts the creature back at the end of its original team's list (RemoveObjectFromTeam, then AddObjectToTeam,
/// 0x006AB9F6), and copies the original team to the current unconditionally (0x006AB9FB): an unchanged creature keeps its
/// team and loses its place to those that joined after it.
#[test]
fn reset_pooled_creature_renews_its_place_in_its_team_0x006ab9f6() {
    let (mut w, area, id) = pooled_world();
    let other = w.add(ObjectType::Creature, "other", "other", area, [0.0; 3]);
    for (o, seq) in [(id, 1), (other, 2)] {
        let x = w.get_mut(o).unwrap();
        x.state.insert("team", 2);
        x.state.insert("team_seq", seq);
    }
    let mut f = Functions::new(&mut w);
    assert_eq!(f.create_object(32, "hurlock.utc", here(area), "", true, 0), id);
    let (team, seq) = {
        let x = f.world.get(id).unwrap();
        (x.state["team"], x.state["team_seq"])
    };
    assert_eq!(
        team, 2,
        "0x006AB9FB: the original is the current where none was recorded"
    );
    assert!(
        seq > f.world.get(other).unwrap().state["team_seq"],
        "the end of the list"
    );
}
