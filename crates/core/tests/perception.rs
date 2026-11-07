//! The perception contracts of a creature's update (`CCCreature::UpdatePerception` 0x006B89B0 and
//! `CCCreature::FindPerceptionNewcomers` 0x006B8540): which PERCEPTION_APPEAR (25) and PERCEPTION_DISAPPEAR (26) events a
//! creature's script receives, in what order, with what ints, and when the stealth countdown is armed.

mod common;

use common::{call, creature, events, world};
use paragon_core::Value::{Int as I, Object as O};
use paragon_core::{APPEAR, DISAPPEAR, World, begin_perception, perceive_one};

/// Every room in view, every sight clear.
fn see(_: &World, _: u32, _: u32) -> bool {
    true
}

/// One frame's perception, every creature at its turn by id.
fn perceive(w: &mut World) {
    let Some(frame) = begin_perception(w, &see) else { return };
    for id in w.ids() {
        perceive_one(w, &frame, id, &see, &see);
    }
}

/// A party member (state `follower_state` 1, the party's ACTIVE) of group 0 at the origin and a creature of group 1, which
/// the default matrix makes hostile to it, `at`.
fn member_and_foe(at: [f32; 3]) -> (World, u32, u32) {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(me).unwrap().state.insert("follower_state", 1);
    let foe = creature(&mut w, area, 1, at);
    (w, me, foe)
}

/// `UpdatePerception` 0x006B8AB8: every id on the pending list that is still a creature gets its APPEAR (int 2 = 1), before
/// the lost are let go (0x006B8AAF, then the walk at 0x006B8B0A): one lost in the same update hears APPEAR, then DISAPPEAR.
#[test]
fn update_perception_announces_a_pending_creature_before_it_is_lost() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    let other = creature(&mut w, area, 0, [5.0, 0.0, 0.0]);
    perceive(&mut w);
    events(&mut w);
    // SetGroupHostility(0, 2, TRUE), then `other` into group 2 (SetGroupId): it goes on `me`'s pending list.
    call(&mut w, me, 467, &[I(0), I(2), I(1)]);
    call(&mut w, me, 470, &[O(other), I(2)]);
    // And it walks off past the 60 m kept range (0x006A8E65) before `me`'s next update.
    w.get_mut(other).unwrap().position = [70.0, 0.0, 0.0];
    perceive(&mut w);
    let mine: Vec<_> = events(&mut w).into_iter().filter(|e| e.0 == me).collect();
    assert_eq!(
        mine,
        [(me, APPEAR, other, vec![1, 0, 1, 0]), (me, DISAPPEAR, other, vec![1])]
    );
}

/// `UpdatePerception` 0x006B8AE1: the lost are walked in the perceived set's order, a `std::set` of ids, so several lost in
/// one update reach the script in ascending id, whatever the order they were perceived in (0x006B8CBB, the walk's next).
#[test]
fn update_perception_loses_several_in_ascending_id() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    let low = creature(&mut w, area, 0, [70.0, 0.0, 0.0]);
    let high = creature(&mut w, area, 0, [0.0, 70.0, 0.0]);
    w.get_mut(me).unwrap().creature.perceived = vec![high, low];
    perceive(&mut w);
    let lost: Vec<u32> = events(&mut w)
        .into_iter()
        .filter(|e| e.0 == me && e.1 == DISAPPEAR)
        .map(|e| e.2)
        .collect();
    assert_eq!(lost, [low, high]);
}

/// `UpdatePerception` 0x006B8BCA: DISAPPEAR's int 0 is `IsHostileTo` of the lost one as it is then, 0 for a creature that no
/// longer exists (0x006B8B4F: the id resolves to none; `IsCreatureHostile` 0x0064B900 answers 0 for a null one).
#[test]
fn update_perception_reports_a_destroyed_hostile_as_not_hostile() {
    let (mut w, me, foe) = member_and_foe([5.0, 0.0, 0.0]);
    perceive(&mut w);
    events(&mut w);
    assert!(w.get(me).unwrap().creature.perceived.contains(&foe));
    w.destroy(foe);
    perceive(&mut w);
    assert_eq!(events(&mut w), [(me, DISAPPEAR, foe, vec![0])]);
}

/// `UpdatePerception` 0x006B8C00: only a creature lost for its stealth alone (every other test of `IsStillPerceived`
/// 0x006A8D60 passed, within 60 m, 0x006A8E79) arms the stealth countdown; a stealthed hostile lost for its distance does
/// not, and the countdown is zeroed as no stealthed hostile was met (0x006B8CFC).
#[test]
fn update_perception_arms_the_stealth_countdown_only_for_one_lost_to_stealth() {
    for (x, armed) in [(5.0, true), (70.0, false)] {
        let (mut w, me, foe) = member_and_foe([x, 0.0, 0.0]);
        w.get_mut(me).unwrap().creature.perceived = vec![foe];
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        perceive(&mut w);
        let countdown = w.get(me).unwrap().creature.stealth_countdown_ms;
        assert_eq!(countdown > 0.0, armed, "a stealthed hostile lost at {x} m");
        assert!(!w.get(me).unwrap().creature.perceived.contains(&foe));
    }
}

/// `FindPerceptionNewcomers` 0x006B8952: a stealthed hostile newcomer in sight, the countdown run out, raises APPEAR through
/// `SendPerceptionAppear(cand, 0, flag)`, whose int 0 is the perceiver's hostility (0x006AFDAE): 1 here, as only a hostile
/// takes this path (0x006B887A), and int 1 its stealth (+0x7F0), while it stays out of the perceived set (0x006B890D).
#[test]
fn find_perception_newcomers_tells_a_stealthed_hostile_as_hostile() {
    let (mut w, me, foe) = member_and_foe([5.0, 0.0, 0.0]);
    w.get_mut(foe).unwrap().state.insert("stealth", 1);
    perceive(&mut w);
    let mine: Vec<_> = events(&mut w).into_iter().filter(|e| e.0 == me).collect();
    assert_eq!(mine, [(me, APPEAR, foe, vec![1, 1, 0, 0])]);
    assert!(!w.get(me).unwrap().creature.perceived.contains(&foe));
}
