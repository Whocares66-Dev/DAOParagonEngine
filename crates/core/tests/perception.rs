//! The perception contracts of a creature's update (`CCCreature::UpdatePerception` 0x006B89B0 and
//! `CCCreature::FindPerceptionNewcomers` 0x006B8540): which PERCEPTION_APPEAR (25) and PERCEPTION_DISAPPEAR (26) events a
//! creature's script receives, in what order, with what ints, and when the stealth countdown is armed.

mod common;

use common::{call, creature, events, world};
use paragon_core::Value::{Int as I, Object as O};
use paragon_core::script_commands::{
    GET_PERCEIVED_CREATURE_LIST, SET_GROUP_HOSTILITY, SET_GROUP_ID, TRIGGER_PERCEPTION,
};
use paragon_core::{APPEAR, DISAPPEAR, Survival, World, begin_perception, perceive_one};

/// Every room in view, every sight clear.
fn see(_: &World, _: u32, _: u32) -> bool {
    true
}

/// Every room seen from every room: no branch of the creature tree is passed by.
fn rooms(_: &World, _: u32) -> paragon_core::RoomMask {
    paragon_core::RoomMask::ALL
}

/// One frame's perception, every creature at its turn by id.
fn perceive(w: &mut World) {
    let Some(frame) = begin_perception(w, &see, &rooms) else {
        return;
    };
    for id in w.ids() {
        perceive_one(w, &frame, id, &see, &rooms, &see);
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
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
    call(&mut w, me, SET_GROUP_ID, &[O(other), I(2)]);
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

/// `AddPerceived` 0x006B3240 puts the id in a `std::set<uint>`: ascending, whatever the order perceived in.
#[test]
fn add_perceived_keeps_the_set_in_ascending_id() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    let low = creature(&mut w, area, 0, [70.0, 0.0, 0.0]);
    let high = creature(&mut w, area, 0, [5.0, 0.0, 0.0]);
    perceive(&mut w);
    assert_eq!(w.get(me).unwrap().creature.perceived, [high]);
    w.get_mut(low).unwrap().position = [6.0, 0.0, 0.0];
    perceive(&mut w);
    let set = &w.get(me).unwrap().creature.perceived;
    assert!(set.contains(&low) && set.windows(2).all(|p| p[0] < p[1]));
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

/// `AddPerceived` (0x006B3240) marks what an active party member takes in as seen by the party (0x006B328B, the other there
/// 0x006B328F) whether or not it was put in the set: TriggerPerception (166) on a stealthed hostile skips the insert
/// (0x006B324D) and still marks it, so its selection ring is drawn.
#[test]
fn add_perceived_0x006b3240_marks_a_stealthed_hostile_seen_by_the_party() {
    let (mut w, me, foe) = member_and_foe([5.0, 0.0, 0.0]);
    w.get_mut(foe).unwrap().state.insert("stealth", 1);
    common::set_health(&mut w, me, 10.0);
    common::set_health(&mut w, foe, 10.0);
    assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(1)]);
    assert!(!w.get(me).unwrap().creature.perceived.contains(&foe));
    assert!(w.get(foe).unwrap().creature.seen_by_party);
}

/// `FindPerceptionNewcomers` 0x006B87A9: a candidate that is not Trackable is never tracked by the party's leader, Sense
/// Darkspawn or no; the level (0x006B87EE) and the darkspawn tests (0x006B8805 the race, 0x006B880F the party's flag 0x20)
/// are reached only past it. Out of the leader's own range (0x006B879B) and of sight, a darkspawn is held in the party's
/// tracked set only while it may be tracked (0x006B895F).
#[test]
fn find_perception_newcomers_tracks_only_a_trackable_darkspawn() {
    fn blind(_: &World, _: u32, _: u32) -> bool {
        false
    }
    for trackable in [1, 0] {
        let (mut w, area) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        common::set_health(&mut w, hero, 10.0);
        let ogre = creature(&mut w, area, 1, [40.0, 0.0, 0.0]);
        common::set_health(&mut w, ogre, 10.0);
        w.get_mut(ogre).unwrap().state.insert("race", 7);
        w.get_mut(ogre).unwrap().state.insert("can_be_tracked", trackable);
        w.survival = Survival {
            range: 45.0,
            darkspawn: true,
            ..Survival::default()
        };
        let Some(frame) = begin_perception(&mut w, &see, &rooms) else {
            panic!("no frame")
        };
        perceive_one(&mut w, &frame, hero, &see, &rooms, &blind);
        assert_eq!(w.tracked.contains(&ogre), trackable == 1, "Trackable {trackable}");
    }
}

/// `ForScript_GetPerceivedCreatureList` (0x006B3330, script command 169): the filter is 0 (every perceived creature, ascending) or
/// 1 (the hostile ones); any other value answers an empty array (0x006B33C4).
#[test]
fn get_perceived_creature_list_0x006b3330_answers_nothing_for_a_filter_other_than_0_or_1() {
    let (mut w, area) = world();
    let hero = w.hero();
    let other = creature(&mut w, area, 5, [2.0, 0.0, 0.0]);
    w.get_mut(hero).unwrap().creature.perceived.push(other);
    let count = |w: &mut World, filter: i32| match call(w, hero, GET_PERCEIVED_CREATURE_LIST, &[O(hero), I(filter)])
        .as_slice()
    {
        [paragon_core::Value::Array(_, items)] => items.len(),
        other => panic!("{other:?}"),
    };
    assert_eq!(count(&mut w, 0), 1);
    assert_eq!(count(&mut w, 2), 0);
    assert_eq!(count(&mut w, -1), 0);
}

/// `CCCreature::QueuePerceivedOfGroup` 0x006B8470: the pending list takes an id by `push_back` (0x006B84CF) with no check for
/// one already there, so two changes of the groups' hostility before the creature's update announce it twice.
#[test]
fn queue_perceived_of_group_pushes_without_a_contains_check() {
    let (mut w, me, foe) = member_and_foe([5.0, 0.0, 0.0]);
    perceive(&mut w);
    events(&mut w);
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(1), I(0)]);
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(1), I(1)]);
    perceive(&mut w);
    let appears = events(&mut w)
        .into_iter()
        .filter(|e| e.0 == me && e.1 == APPEAR && e.2 == foe)
        .count();
    assert_eq!(appears, 2);
}
