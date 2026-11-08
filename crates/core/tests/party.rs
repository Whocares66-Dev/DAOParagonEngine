//! The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
//! party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
//! 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).

mod common;

use common::{creature, world};
use paragon_core::{
    CommandData, DEATHBLOW, FLAG_PLAYER, FLAG_REGOAL, Functions, MOVE_DELAY, MOVE_TO_LOCATION, Motion, follow_update,
    group_move, restore_follower_state, select_all, selection, should_move, slot_of, would_be_location,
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

/// A hero, active and in the party, at the origin facing +y, and `n` active members at `at`, each perceived by it.
fn party_of(n: usize, at: [f32; 3]) -> (paragon_core::World, Vec<u32>) {
    let (mut w, area) = world();
    let hero = w.hero();
    w.get_mut(hero).unwrap().active = true;
    w.get_mut(hero).unwrap().set_facing(0.0);
    restore_follower_state(&mut w, hero, 1);
    let members = (0..n)
        .map(|_| {
            let m = creature(&mut w, area, 0, at);
            restore_follower_state(&mut w, m, 1);
            w.get_mut(hero).unwrap().creature.perceived.push(m);
            m
        })
        .collect();
    (w, members)
}

/// `PartyFollow::ShouldMove` 0x00760A06-0x00760AA7: a follower sets off by its distance from where a walking leader is
/// going (its path's end), not from where the leader is, and a standing leader is given 2 m more of room; so a follower
/// close behind a leader who has just set off on a long walk follows, and the same follower behind a standing leader
/// stays.
#[test]
fn party_follow_should_move_0x00760980_measures_a_walking_leader_from_its_paths_end() {
    let (mut w, members) = party_of(1, [0.0, -3.0, 0.0]);
    let hero = w.hero();
    assert!(
        !should_move(&Functions::new(&mut w), members[0], hero, 0),
        "3 m behind a standing leader: within its room"
    );
    w.party_state.motion.insert(
        hero,
        Motion {
            destination: [0.0, 10.0, 0.0],
            direction: [0.0, 1.0],
        },
    );
    assert!(
        should_move(&Functions::new(&mut w), members[0], hero, 0),
        "13 m from where the leader walks to"
    );
}

/// `PartyFollow::ShouldMove` 0x00760BC1-0x00760BF8: a move holds a follower back only while it is the player's: its flag 6
/// read from the current command while that has sub-actions left, else from the queue's first. A player's move that has
/// finished its walk, nothing queued after it, holds it back no more.
#[test]
fn party_follow_should_move_0x00760980_lets_a_finished_players_move_follow() {
    let (mut w, members) = party_of(1, [0.0, -20.0, 0.0]);
    let (hero, m) = (w.hero(), members[0]);
    let mut order = CommandData {
        id: 9,
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    };
    order.set_flag(FLAG_PLAYER, true);
    w.get_mut(m).unwrap().current = Some(order);
    assert!(
        !should_move(&Functions::new(&mut w), m, hero, 0),
        "the player's move under way is left alone"
    );
    w.get_mut(m).unwrap().finished = Some((9, 0));
    assert!(
        should_move(&Functions::new(&mut w), m, hero, 0),
        "its walk done, the follower follows"
    );
}

/// `PartyFollow::ShouldMove` 0x00760AFC: the leader's Deathblow holds the party only while it is the leader's current
/// command (`GetCurrentCommandType` 0x0073C600 reads no queue); one queued behind something else does not.
#[test]
fn party_follow_should_move_0x00760980_holds_for_the_leaders_current_deathblow_alone() {
    let (mut w, members) = party_of(1, [0.0, -20.0, 0.0]);
    let hero = w.hero();
    let deathblow = CommandData {
        kind: DEATHBLOW,
        ..CommandData::default()
    };
    w.get_mut(hero).unwrap().commands.push_back(deathblow.clone());
    assert!(should_move(&Functions::new(&mut w), members[0], hero, 0));
    w.get_mut(hero).unwrap().current = Some(deathblow);
    assert!(!should_move(&Functions::new(&mut w), members[0], hero, 0));
}

/// `CCParty::MoveGroupTo` 0x00638B4B-0x00638BDE: the extra 300 ms is the whole group's or nobody's, by whether the
/// controlled creature is farther from the point than the selection's last creature; a member nearer the point than the
/// controlled creature gets no extra of its own.
#[test]
fn move_group_to_0x006389f0_puts_the_groups_extra_wait_by_its_last_creature() {
    let (mut w, members) = party_of(2, [0.0, 8.0, 0.0]);
    w.get_mut(members[1]).unwrap().position = [0.0, -5.0, 0.0];
    select_all(&mut w);
    assert_eq!(selection(&w).last(), Some(&members[1]));
    group_move(&mut Functions::new(&mut w), [0.0, 10.0, 0.0], true, None);
    let delay = |o: u32| {
        let c = w.get(o).unwrap();
        c.commands.front().map(|c| c.ints[MOVE_DELAY])
    };
    assert_eq!((delay(members[0]), delay(members[1])), (Some(300), Some(600)));
}

/// `CCParty::MoveGroupTo` 0x00638A9F-0x00638B25: the formation's sides swap only for a point strictly behind the controlled
/// creature; a point exactly where it stands takes its orientation for the way, and so is ahead and swaps nothing.
#[test]
fn move_group_to_0x006389f0_swaps_sides_only_behind() {
    let (mut w, _) = party_of(1, [0.0, -20.0, 0.0]);
    let hero = w.hero();
    w.get_mut(hero).unwrap().position = [3.0, 0.0, 0.0];
    w.party_state.follow.since_flip = 1.0;
    group_move(&mut Functions::new(&mut w), [3.0, 0.0, 0.0], true, None);
    assert!(!w.party_state.follow.swapped, "its own spot");
    group_move(&mut Functions::new(&mut w), [3.0, -5.0, 0.0], true, None);
    assert!(w.party_state.follow.swapped, "behind it");
}

/// `PartyFollow::Update` 0x00761042 (`SetVector(1)`, `SetFlag(3, 1)`, `SetFlag(1, 1)`, `SetFlag(6, 0)` on the front sub-action
/// of a move under way): the retarget sets flag 3 whether or not the spot moved, and the move update (0x007A9307) is the one
/// that clears it, so a follow of a standing leader still has its follower's path searched again at every plan.
#[test]
fn party_follow_update_0x00760dc0_sets_the_regoal_flag_on_a_move_under_way_even_for_the_same_spot() {
    let (mut w, area) = world();
    let hero = w.hero();
    w.get_mut(hero).unwrap().active = true;
    restore_follower_state(&mut w, hero, 1);
    let member = creature(&mut w, area, 0, [10.0, 0.0, 0.0]);
    restore_follower_state(&mut w, member, 1);
    w.get_mut(hero).unwrap().creature.perceived.push(member);
    w.get_mut(member).unwrap().current = Some(CommandData {
        id: 7,
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    });
    follow_update(&mut Functions::new(&mut w), None);
    let spot = |w: &paragon_core::World| w.get(member).unwrap().current.as_ref().and_then(|c| c.location);
    let first = spot(&w).expect("retargeted in place");
    assert!(w.get(member).unwrap().current.as_ref().unwrap().flag(FLAG_REGOAL));
    // The move update takes the flag (0x007A9307); the next plan, for the same spot, sets it again.
    w.get_mut(member)
        .unwrap()
        .current
        .as_mut()
        .unwrap()
        .set_flag(FLAG_REGOAL, false);
    follow_update(&mut Functions::new(&mut w), None);
    assert_eq!(spot(&w), Some(first));
    assert!(w.get(member).unwrap().current.as_ref().unwrap().flag(FLAG_REGOAL));
}
