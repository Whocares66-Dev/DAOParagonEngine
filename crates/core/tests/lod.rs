//! Contracts of the LodManager's pass timing, queues and origin, through core's public API (DAOLib dev/PARTY.md, "The origin is
//! ChunkManager +0x550"; the exe's address in each name).

mod common;

use common::{creature, world};
use paragon_core::performing::{BandCountdown, Candidate, ChunkOrigin, LodManager, PassContext};
use paragon_core::{BAND_PERIOD, band};

fn cx(explore: bool) -> PassContext {
    PassContext {
        explore,
        cutscene: false,
        dt: 0.0,
        game_dt: 0.0,
    }
}

/// A clock that moves `step` ms at each reading.
fn ticking(step: u64) -> impl FnMut() -> u64 {
    let mut now = 0;
    move || {
        now += step;
        now
    }
}

/// LodManager::Update 0x00619060: the timer takes dt off at each call and a pass is due when it is below 0, then it
/// reloads from 0x00B03C10 (a third of a second). The constructor 0x00618CC0 stores 0.0, so the first call that takes time
/// is due.
#[test]
fn lod_manager_update_is_due_when_the_timer_falls_below_zero_then_reloads() {
    let mut timer = BandCountdown::default();
    assert!(!timer.update(0.0), "0.0 is not below 0: a call with no time is not due");
    assert!(timer.update(0.01), "the first call that takes time is due");
    let step = BAND_PERIOD / 4.0;
    for _ in 0..3 {
        assert!(!timer.update(step), "not due inside the interval");
    }
    assert!(timer.update(step * 1.5), "due once the time taken passes the interval");
    assert!(!timer.update(step), "and reloaded");
}

/// CCObject::SetActive 0x00698DD5, CCParty::Add 0x00637786 and GameMode::Enter 0x00694B99 write -1.0 to the timer: the
/// next update's pass is due, whatever time it takes.
#[test]
fn lod_manager_timer_set_to_minus_one_is_due_at_the_next_update() {
    let mut timer = BandCountdown::default();
    assert!(timer.update(0.01));
    timer.ask();
    assert!(timer.update(0.0), "-1 is below 0 with no time taken");
    assert!(!timer.update(0.0));
}

/// A cut's start and a conversation line's show call LodManager::Update with a thousand seconds (0x007E3EE4, 0x0068E714):
/// due however fresh the timer.
#[test]
fn lod_manager_update_with_a_thousand_seconds_is_always_due() {
    let mut timer = BandCountdown::default();
    assert!(timer.update(0.01));
    assert!(!timer.update(0.0));
    assert!(timer.update(1000.0));
}

/// GameMode::Update 0x00694640 and ChunkManager::Update 0x005CA1B0: the camera sets this frame's focus, the LOD pass reads
/// +0x550, then the module update copies the focus there. So a pass reads the focus of the frame before.
#[test]
fn game_mode_update_lod_pass_reads_the_previous_frames_focus() {
    let mut origin = ChunkOrigin::default();
    assert_eq!(origin.point(), None, "nothing copied yet");
    let mut frames = Vec::new();
    for x in [1.0, 2.0, 3.0] {
        // The pass first, the copy after.
        frames.push(origin.point());
        origin.copy_focus([x, 0.0, 0.0], true);
    }
    assert_eq!(frames, vec![None, Some([1.0, 0.0, 0.0]), Some([2.0, 0.0, 0.0])]);
    assert_eq!(origin.point(), Some([3.0, 0.0, 0.0]));
}

/// ChunkManager::Update 0x005CA1B0 (0x005CA329): in explore the viewer jumped when it moved more than 30 m (900 squared,
/// 3-D) from the last copy; in combat or from nowhere it never did.
#[test]
fn chunk_manager_update_viewer_jump_is_over_thirty_metres_in_explore() {
    let mut origin = ChunkOrigin::default();
    assert!(
        !origin.copy_focus([0.0; 3], true),
        "a first copy has nothing to jump from"
    );
    assert!(!origin.copy_focus([30.0, 0.0, 0.0], true), "exactly 30 m is not over");
    assert!(
        origin.copy_focus([30.0, 0.0, 30.5], true),
        "3-D: over 30 m by the height"
    );
    assert!(!origin.copy_focus([90.0, 0.0, 30.5], false), "game mode 0 only");
    assert!(!origin.copy_focus([95.0, 0.0, 30.5], true), "a short step");
}

/// LodManager::UpdateObjectBand 0x00618A90: beyond band 2's outer edge (29.5) an object is put in band 3 at once; a class 0
/// object in explore is band 0 at once; any other is queued by its class and left to ClassifyDistancesTimed.
#[test]
fn lod_manager_update_object_band_puts_far_and_party_at_once_and_queues_the_rest() {
    let (mut w, area) = world();
    let far = creature(&mut w, area, 0, [0.0; 3]);
    let party = creature(&mut w, area, 0, [0.0; 3]);
    let near_a = creature(&mut w, area, 0, [0.0; 3]);
    let near_b = creature(&mut w, area, 0, [0.0; 3]);
    let list = [
        Candidate {
            id: far,
            distance: 40.0,
            class: 2,
        },
        Candidate {
            id: party,
            distance: 20.0,
            class: 0,
        },
        Candidate {
            id: near_a,
            distance: 12.0,
            class: 2,
        },
        Candidate {
            id: near_b,
            distance: 3.0,
            class: 2,
        },
    ];
    let mut m = LodManager::default();
    // A budget of 1 ms with a clock that moves 5 ms per reading lets one entry through.
    let mut slow = ticking(5);
    m.update(&mut w, 0.5, cx(true), |_| Some(list.to_vec()), 1, &mut slow);
    assert_eq!(band(&w, far), Some(3), "beyond 29.5 at once");
    assert_eq!(band(&w, party), Some(0), "class 0 in explore at once");
    assert_eq!(
        m.waiting(),
        [0, 0, 1],
        "one entry went through the budget, the other waits"
    );
    assert_eq!(
        band(&w, near_b),
        Some(0),
        "the nearer entry of the queue goes first (LodLess)"
    );
    assert_eq!(band(&w, near_a), None, "and the farther waits");
    // The next update, no countdown due, drains the rest with no budget.
    let mut clock = ticking(0);
    let due = m.update(&mut w, 0.0, cx(true), |_| unreachable!("not due"), 0, &mut clock);
    assert!(!due);
    assert_eq!(m.waiting(), [0, 0, 0]);
    assert_eq!(band(&w, near_a), Some(2), "12 m is band 2");
}

/// ClassifyDistancesTimed 0x00618F80: the queues empty class 0 first, and a spent budget stops the queues after it too.
#[test]
fn lod_manager_classify_distances_timed_drains_class_0_before_the_others_and_stops_on_the_budget() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [0.0; 3]);
    let b = creature(&mut w, area, 0, [0.0; 3]);
    let list = [
        Candidate {
            id: b,
            distance: 1.0,
            class: 2,
        },
        Candidate {
            id: a,
            distance: 15.0,
            class: 0,
        },
    ];
    let mut m = LodManager::default();
    // Not explore: class 0 is queued like the rest.
    let mut slow = ticking(5);
    m.update(&mut w, 0.5, cx(false), |_| Some(list.to_vec()), 1, &mut slow);
    assert_eq!(band(&w, a), Some(2), "class 0 went first, though farther");
    assert_eq!(band(&w, b), None, "the budget was spent before class 2");
    assert_eq!(m.waiting(), [0, 0, 1]);
}

/// LodManager::Update 0x00619060: with no area layout (UpdateOrigin false) nothing is rebuilt, but the timer reloads.
#[test]
fn lod_manager_update_without_an_origin_rebuilds_nothing() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let mut m = LodManager::default();
    let mut clock = ticking(0);
    assert!(m.update(&mut w, 0.5, cx(true), |_| None, 0, &mut clock));
    assert_eq!(band(&w, c), None);
    assert!(!m.update(&mut w, 0.0, cx(true), |_| unreachable!(), 0, &mut clock));
}

/// LodManager::BandDistance 0x006170F0 ends a creature's distance: a dead one that is not an active party member is x1.2
/// (0x0061721C, IsActivePartyMember), a living one and a dead party member as they are; a door's is halved (0x00617240).
#[test]
fn lod_manager_band_distance_scales_the_dead_who_are_not_in_the_party_and_doors() {
    use paragon_core::performing::adjusted_distance;
    let (mut w, area) = world();
    let hero = w.hero();
    let other = creature(&mut w, area, 1, [0.0; 3]);
    let door = w.add(paragon_core::ObjectType::Placeable, "d", "d", area, [0.0; 3]);
    assert_eq!(adjusted_distance(&w, other, 10.0, false), 10.0);
    common::set_health(&mut w, other, 0.0);
    common::set_health(&mut w, hero, 0.0);
    assert_eq!(adjusted_distance(&w, other, 10.0, false), 12.0);
    assert_eq!(
        adjusted_distance(&w, hero, 10.0, false),
        10.0,
        "a dead party member keeps its distance"
    );
    assert_eq!(adjusted_distance(&w, door, 10.0, true), 5.0);
    assert_eq!(adjusted_distance(&w, door, 10.0, false), 10.0);
}
