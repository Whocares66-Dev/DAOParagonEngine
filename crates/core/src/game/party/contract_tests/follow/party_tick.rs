//! Party update timing, replanning, and inventory events.

use super::*;
use crate::test_support::trace::{Seen, Trace, seen};

/// The sides flip at most this often, seconds (0x00C1CED0).
const FLIP_EVERY: f32 = 0.26;

/// script.ldf's EVENT_TYPE_INVENTORY_FULL (0x00631065).
const EVENT_INVENTORY_FULL: i32 = crate::scripting::event_types::inventory_full::KIND;

/// `CCParty::Update` (0x00630F60) run by `seconds`, over scripts that have none: each event asked of one is logged as
/// "no script {name} for event {kind} of {object}".
fn party_update(w: &mut World, seconds: f32) {
    let mut scripts = crate::scripting::delivery::NoScripts;
    let mut f = functions(w);
    f.game.scripts = Some(&mut scripts);
    party_follow(&mut f.game, seconds, None);
}

/// A lone hero, controlled, its catch-up set, so a run of the follow update (its `ResetCatchUp`) shows.
fn lone_hero() -> (World, u32) {
    let (mut w, _) = party(0, Vec3::ZERO);
    let hero = w.hero();
    set_selection(&mut w, hero, false);
    w.party_state_mut().catch_up.insert(hero, 2.0);
    (w, hero)
}

/// What a step of the party's tick shows: an event raised, or a follower holding an order (a command under way or
/// queued) by then.
#[derive(Clone, Debug, PartialEq)]
enum Tick {
    Event(Seen),
    Ordered(u32),
}

/// What the step left: the events raised since the last look, then each of `followers` holding an order.
fn tick_seen(w: &mut World, followers: &[u32]) -> Vec<Tick> {
    let mut out: Vec<Tick> = seen(w).into_iter().map(Tick::Event).collect();
    out.extend(
        followers
            .iter()
            .filter(|&&o| goal(w, o).is_some())
            .map(|&o| Tick::Ordered(o)),
    );
    out
}

/// When the controlled creature's own update runs, the party shall plan the followers at the update that brings the
/// time gathered since the last plan past 0.5 s. [CCParty::Update 0x00630F60: 0x00630FBA; the period 0x00B05774]
#[test]
fn the_party_plans_each_time_half_a_second_has_gathered() {
    // (case, each update's seconds, the update the plan comes at)
    let cases = [
        ("updates of 0.25 s", 0.25, 3),
        ("updates of 0.3 s", 0.3, 2),
        ("updates of 0.5 s: 0.5 s is not past it", 0.5, 2),
        ("updates of 0.6 s", 0.6, 1),
    ];
    for (case, seconds, at) in cases {
        eprintln!("case: {case}");
        let (mut w, f) = party(1, BEHIND);
        let trace = Trace::run(&mut w, |w| tick_seen(w, &f), |_| {}, 4, |w| follow(w, seconds));
        trace.within_updates(at, at, &Tick::Ordered(f[0]));
    }
}

/// When an item add has filled the backpack, the party shall deliver INVENTORY_FULL (85) to the module, from the
/// module, at the next plan's update, once. [CCParty::Update 0x00630F60: 0x00631005, 0x00631084; OnItemAdded
/// 0x006313DA]
#[test]
fn a_full_backpack_is_told_at_the_plans_update() {
    let (mut w, f) = party(1, BEHIND);
    let module = w.module();
    let full = Tick::Event(Seen::Delivered {
        to: module,
        kind: EVENT_INVENTORY_FULL,
        creator: module,
        ints: vec![],
    });
    let trace = Trace::run(
        &mut w,
        |w| tick_seen(w, &f),
        |w| w.party_state_mut().inventory_full = true,
        6,
        |w| follow(w, 0.25),
    );
    trace.within_updates(3, 3, &full);
    trace.within_updates(3, 3, &Tick::Ordered(f[0]));
    assert_eq!(trace.count(&full), 1, "once");
}

/// When the party delivers INVENTORY_FULL, the event shall name no target, so the module's script reads -1 for it.
/// [CCParty::Update 0x00630F60: the creator at 0x0063106C, no +0x28 written; DeliverNow 0x00631084]
#[test]
fn a_full_backpacks_event_names_no_target() {
    let (mut w, _) = party(1, BEHIND);
    w.party_state_mut().inventory_full = true;
    w.take_raised_now();
    let mut told = Vec::new();
    for _ in 0..3 {
        follow(&mut w, 0.25);
        told.extend(
            w.take_raised_now()
                .into_iter()
                .filter(|(_, e)| e.kind == EVENT_INVENTORY_FULL),
        );
    }
    let module = w.module();
    let [(to, e)] = &told[..] else { panic!("{told:?}") };
    assert_eq!((*to, e.creator, e.target), (module, module, OBJECT_INVALID));
}

/// When the sides flip more than 0.26 s after the last flip, the party shall immediately give each follower its
/// neighbour's slot (0 and 1, 3 and 4, ...; 2 its own); a second flip gives them back. [0x0062EB50: 0x0062EB63,
/// 0x0062EB72, 0x0062EB7D; 0x00C1CED0; SlotLocation 0x00760614]
#[test]
fn a_flip_gives_each_follower_its_neighbours_slot() {
    // (case, seconds since the last flip, whether the sides swap)
    let cases = [
        ("past 0.26 s", FLIP_EVERY + 0.01, true),
        ("at 0.26 s", FLIP_EVERY, false),
        ("under 0.26 s", 0.1, false),
    ];
    for (case, since, swaps) in cases {
        let (mut w, f) = party(1, BEHIND);
        let hero = w.hero();
        let [own, neighbours] = [0, 1].map(|slot| would_be(&w, hero, slot, false, None).unwrap());
        w.party_state_mut().follow.since_flip = since;
        flip_sides(&mut w);
        let spot = |w: &mut World| would_be_of(w, f[0], hero, None).unwrap();
        assert!(near(spot(&mut w), if swaps { neighbours } else { own }), "{case}");
        if swaps {
            w.party_state_mut().follow.since_flip = since;
            flip_sides(&mut w);
            assert!(near(spot(&mut w), own), "{case}: a second flip swaps them back");
        }
    }
    // The neighbour of each slot, in both formations.
    let neighbour = [1, 0, 2, 4, 3, 6, 5, 8, 7, 10, 9];
    for (arrival, table) in [(false, WALKING), (true, ARRIVAL)] {
        for (slot, &other) in neighbour.iter().enumerate() {
            assert_eq!(
                slot_offset(slot, arrival, true),
                table[other],
                "slot {slot}, arrival {arrival}"
            );
            assert_eq!(
                slot_offset(slot, arrival, false),
                table[slot],
                "slot {slot}, arrival {arrival}"
            );
        }
    }
}

/// When the party's sides flip, the party shall plan the followers at the update that brings more than 1.0 s since the
/// flip, not before. [0x0062EB50: 0x0062EB7D]
#[test]
fn a_flip_puts_the_next_plan_off() {
    // (case, seconds since the last flip, the update of 0.25 s the plan comes at)
    let cases = [
        ("past 0.26 s: put off", FLIP_EVERY + 0.01, 5),
        ("at 0.26 s: no flip", FLIP_EVERY, 3),
        ("under 0.26 s: no flip", 0.1, 3),
    ];
    for (case, since, at) in cases {
        eprintln!("case: {case}");
        let (mut w, f) = party(1, BEHIND);
        w.party_state_mut().follow.since_flip = since;
        let trace = Trace::run(&mut w, |w| tick_seen(w, &f), flip_sides, 6, |w| follow(w, 0.25));
        trace.within_updates(at, at, &Tick::Ordered(f[0]));
    }
}

/// When a command's drive forces a replan, the party shall plan the followers at the next update, however little time
/// it brings, and keep the sides. [ForceReplan 0x0062EB90; the drive 0x007A8E1F, 0x007A8F6D]
#[test]
fn a_replan_plans_at_the_next_update() {
    // (case, whether the sides were just flipped)
    for (case, flipped) in [("after a plan", false), ("after a flip", true)] {
        let (mut w, f) = party(1, BEHIND);
        let hero = w.hero();
        if flipped {
            w.party_state_mut().follow.since_flip = FLIP_EVERY + 0.01;
            flip_sides(&mut w);
        }
        let before = would_be_of(&mut w, f[0], hero, None);
        let trace = Trace::run(&mut w, |w| tick_seen(w, &f), replan, 1, |w| follow(w, 0.01));
        trace.at_next_update(&Tick::Ordered(f[0]));
        assert_eq!(would_be_of(&mut w, f[0], hero, None), before, "{case}: the sides kept");
    }
}

/// When the controlled creature's own update does not run, the party shall never plan the followers.
/// [CCCreature::Update 0x006BE85A, 0x006BE876]
#[test]
fn the_tick_plans_only_in_the_controlled_creatures_update() {
    // (case, the statue flag that keeps its update from running the tick, whether the follower is sent)
    for (case, statue, sent) in [("a statue", 1, false), ("not a statue", 0, true)] {
        let (mut w, f) = party(1, BEHIND);
        let hero = w.hero();
        w.creature_data_mut(hero).statue.is_statue = statue != 0;
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]).is_some(), sent, "{case}");
    }
}

/// At a plan's update, the party shall immediately run the follow (its catch-up reset showing it) only with more than
/// one active member or any id in the non-party list. [CCParty::Update 0x00630F60: 0x00630FCD, 0x00630FD2-0x00630FEA]
#[test]
fn the_follow_runs_only_with_someone_to_follow() {
    // (case, the world and the creature whose catch-up shows, whether the follow ran)
    let cases: [(&str, fn() -> (World, u32), bool); 3] = [
        ("the hero alone", lone_hero, false),
        (
            "a destroyed id in the non-party list",
            || {
                let (mut w, hero) = lone_hero();
                let gone = non_party(&mut w, "gone", Vec3::new(3.0, 0.0, 0.0));
                w.destroy(gone);
                (w, hero)
            },
            true,
        ),
        (
            "a second member, the party holding",
            || {
                let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
                let hero = w.hero();
                set_selection(&mut w, hero, false);
                w.party_state_mut().hold = true;
                w.party_state_mut().catch_up.insert(f[0], 2.0);
                (w, f[0])
            },
            true,
        ),
    ];
    for (case, make, ran) in cases {
        let (mut w, o) = make();
        party_update(&mut w, 1.0);
        assert_eq!(!w.party_state().catch_up.contains_key(&o), ran, "{case}");
    }
}
