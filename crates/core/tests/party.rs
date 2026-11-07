//! The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
//! party asks for it (`GetFollowerWouldBeLocation` 0x00632640).

mod common;

use common::{creature, world};
use paragon_core::{restore_follower_state, slot_of, would_be_location};

/// `GetFollowerSlot` 0x00631DE4 (`JL` on the index among the followers outside the party, then `OR EAX, -1`): a creature
/// neither in the active party (0x00631DAF, 0x00631DBA) nor among those followers has slot -1, past the table, so
/// GetFollowerWouldBeLocation gives it the leader's own place rather than a formation slot.
#[test]
fn get_follower_slot_0x00631d90_gives_a_stranger_no_slot() {
    let (mut w, area) = world();
    let hero = w.hero();
    w.get_mut(hero).unwrap().active = true;
    restore_follower_state(&mut w, hero, 1);
    let member = creature(&mut w, area, 0, [2.0, 0.0, 0.0]);
    restore_follower_state(&mut w, member, 1);
    let stranger = creature(&mut w, area, 0, [5.0, 5.0, 0.0]);
    let leader_at = w.get(hero).unwrap().position;
    assert_eq!(slot_of(&w, stranger, hero), None);
    assert_eq!(would_be_location(&w, stranger, hero), Some(leader_at));
    assert_eq!(
        slot_of(&w, member, hero),
        Some(0),
        "the member behind the leader takes the first slot"
    );
}
