//! The creature's requirements: a stealthed hostile, announced and never taken in, and the stealth check's countdown
//! (`CCCreature` +0xC38, +0xC3C; `ResetStealthCheckCountdown` 0x006A3690; `UpdatePerception` 0x006B89B0).

use super::*;

/// One update of these tests, in milliseconds.
const UPDATE_MS: f32 = 100.0;
/// globals.gda's STEALTH_CHECK_INTERVAL_MS as the game ships it, in milliseconds.
const INTERVAL_MS: f32 = 6000.0;

/// The steps (0 the first update, n the n-th after it) at which `to` was told a stealthed APPEAR (int 1 = 1) of `of`,
/// over `1 + updates` updates of [`UPDATE_MS`]; `between` changes the world before the update of its step.
fn stealth_appears(
    w: &mut World,
    data: &crate::test_support::TableRows,
    sight: &dyn Fn(usize) -> Sight,
    (to, of): (u32, u32),
    updates: usize,
    between: &mut dyn FnMut(&mut World, usize),
) -> Vec<usize> {
    let mut at = Vec::new();
    for step in 0..=updates {
        between(w, step);
        frames_with(w, &sight(step), Some(data), &[UPDATE_MS]);
        if told(w, to)
            .iter()
            .any(|e| e.0 == APPEAR && e.1 == of && e.2.get(1) == Some(&1))
        {
            at.push(step);
        }
    }
    at
}

/// Whenever a stealthed hostile stands in a creature's range and sight, perception shall queue APPEAR (int 1 = 1) at
/// each update its countdown has run out, never taking it in. [FindPerceptionNewcomers 0x006B8540: 0x006B887A,
/// 0x006B890D, 0x006B8952; ResetStealthCheckCountdown 0x006A3690: the sides 0x006A36CC-0x006A36D6, the value cut to
/// whole ms 0x006A36ED, 0.0 without the cell 0x006A36D8; UpdatePerception's count 0x006B8A3D-0x006B8A55]
#[test]
fn a_stealthed_hostile_is_announced_each_time_the_countdown_runs_out() {
    // (case, the perceiver's side, the hostile's, the global's Value, updates after the first, the steps told)
    use Side::*;
    const SHIPPED: Option<f32> = Some(INTERVAL_MS);
    const CASES: [(&str, Side, Side, Option<f32>, usize, &[usize]); 5] = [
        ("two outsiders", Outsider, Outsider, SHIPPED, 3, &[0, 1, 2, 3]),
        ("a member's, past 6000 ms", Member, Outsider, SHIPPED, 61, &[0, 60]),
        ("an outsider's of a member", Outsider, Member, SHIPPED, 61, &[0, 60]),
        ("2500.9 ms cut to 2500", Member, Outsider, Some(2500.9), 26, &[0, 25]),
        ("no interval: armed to 0", Member, Outsider, None, 3, &[0, 1, 2, 3]),
    ];
    for (name, perceiver, hidden, interval, updates, steps) in CASES {
        let (mut w, area) = world();
        let (me, foe) = stealthed_hostile(&mut w, area, perceiver, hidden);
        let data = tables(interval);
        let told = stealth_appears(&mut w, &data, &|_| Sight::default(), (me, foe), updates, &mut |_, _| {});
        assert_eq!(told, steps, "{name}");
        assert!(!perceives(&mut w, me, foe), "{name}: never taken in");
    }
}

/// What a perceived hostile does at the step it changes.
type Turn = fn(&mut World, u32);

fn into_stealth(w: &mut World, f: u32) {
    template_field(w, f, "creature.concealment.stealth_mode", 1);
}
fn walks_off(w: &mut World, f: u32) {
    w.place_mut(f).unwrap().position = Vec3::new(70.0, 0.0, 0.0);
}

/// When a creature lets a perceived hostile go for its stealth alone, perception shall arm its stealth countdown afresh
/// at that update, a running one included. [UpdatePerception 0x006B8C00, ResetStealthCheckCountdown(id, true)
/// 0x006B8C07; IsStillPerceived's stealth test 0x006A8E79]
#[test]
fn a_hostile_lost_to_its_stealth_arms_the_countdown_afresh() {
    // (case, what the perceived hostile does at step 30, the steps the other stealthed hostile is announced at)
    const CASES: [(&str, Turn, &[usize]); 2] = [
        ("it goes into stealth 3000 ms in", into_stealth, &[0, 90]),
        ("it walks 70 m off 3000 ms in", walks_off, &[0, 60]),
    ];
    for (name, turn, steps) in CASES {
        let (mut w, area) = world();
        let (me, hidden) = stealthed_hostile(&mut w, area, Side::Member, Side::Outsider);
        let seen = creature(&mut w, area, 1, Vec3::new(5.0, -1.0, 0.0));
        let data = tables(Some(INTERVAL_MS));
        let told = stealth_appears(
            &mut w,
            &data,
            &|_| Sight::default(),
            (me, hidden),
            91,
            &mut |w, step| {
                if step == 30 {
                    turn(w, seen);
                }
            },
        );
        assert_eq!(told, steps, "{name}");
    }
}

/// If an update meets no stealthed hostile and lets none go for its stealth, then perception shall zero the creature's
/// stealth countdown at that update, so the next one met is announced at once. [UpdatePerception 0x006B8CFE, after the
/// lost walk 0x006B8C10 and the newcomers 0x006B8CF0; FindPerceptionNewcomers passes a hostile out of sight before its
/// stealth test, 0x006B88ED]
#[test]
fn an_update_meeting_no_stealthed_hostile_zeroes_the_countdown() {
    // (case, the steps the hostile is out of sight, the steps it is announced at)
    const CASES: [(&str, std::ops::Range<usize>, &[usize]); 2] = [
        ("in sight throughout", 0..0, &[0, 60]),
        ("out of sight from 1000 to 2000 ms", 10..20, &[0, 20, 80]),
    ];
    for (name, unseen, steps) in CASES {
        let (mut w, area) = world();
        let (me, foe) = stealthed_hostile(&mut w, area, Side::Member, Side::Outsider);
        let data = tables(Some(INTERVAL_MS));
        let sight = |step: usize| Sight {
            blind: if unseen.contains(&step) {
                vec![(me, foe)]
            } else {
                Vec::new()
            },
            ..Sight::default()
        };
        let told = stealth_appears(&mut w, &data, &sight, (me, foe), 81, &mut |_, _| {});
        assert_eq!(told, steps, "{name}");
    }
}
