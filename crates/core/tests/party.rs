//! The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
//! party asks for it (`GetFollowerWouldBeLocation` 0x00632640).

mod common;

use common::{creature, world};
use paragon_core::{
    CommandData, Functions, MOVE_TO_LOCATION, follow_update, restore_follower_state, slot_of, would_be_location,
};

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

/// `PartyFollow::Update` 0x00761031: a perceived follower gets its catch-up (`SetCatchUp` 0x00760460: off screen, out of
/// combat, (d - 2) / 2.5 more than 2 m from the leader) before its command is looked at, so one whose current move has no
/// sub-action left (0x0076104F) still runs faster to catch up, though its move is neither retargeted nor replaced.
#[test]
fn party_follow_update_0x00760dc0_gives_a_finished_move_its_catch_up() {
    let (mut w, area) = world();
    let hero = w.hero();
    w.get_mut(hero).unwrap().active = true;
    restore_follower_state(&mut w, hero, 1);
    let member = creature(&mut w, area, 0, [10.0, 0.0, 0.0]);
    restore_follower_state(&mut w, member, 1);
    w.get_mut(hero).unwrap().creature.perceived.push(member);
    let o = w.get_mut(member).unwrap();
    o.current = Some(CommandData {
        id: 7,
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    });
    o.finished = Some((7, 0));
    follow_update(&mut Functions::new(&mut w), None);
    let catch_up = w.party_state.catch_up.get(&member).copied();
    assert!(catch_up.is_some_and(|c| (c - 3.2).abs() < 1e-4), "{catch_up:?}");
    assert_eq!(
        w.get(member).unwrap().current.as_ref().map(|c| c.id),
        Some(7),
        "the finished move is left alone"
    );
}

/// `PartyFollow::Update` 0x00761111 to 0x0076111C: a follower the leader does not perceive is jumped to its slot, turned
/// first to the leader's orientation vector normalized in 3-D (`Vector3::Normalized`, then `CCObject::SetOrientation`), so a
/// tilted leader's tilt goes with it rather than its yaw alone.
#[test]
fn party_follow_update_0x00760dc0_turns_a_jumped_follower_to_the_leaders_vector() {
    let (mut w, area) = world();
    let hero = w.hero();
    w.get_mut(hero).unwrap().active = true;
    w.get_mut(hero).unwrap().orientation = [0.0, 3.0, 4.0];
    restore_follower_state(&mut w, hero, 1);
    let member = creature(&mut w, area, 0, [40.0, 0.0, 0.0]);
    restore_follower_state(&mut w, member, 1);
    follow_update(&mut Functions::new(&mut w), None);
    let v = w.get(member).unwrap().orientation;
    assert!(
        (v[0]).abs() < 1e-6 && (v[1] - 0.6).abs() < 1e-6 && (v[2] - 0.8).abs() < 1e-6,
        "{v:?}"
    );
}
