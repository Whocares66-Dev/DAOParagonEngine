//! `CSAreaList::UpdateStep` (0x006FA700): one area of the current list a frame, its effects holder updated
//! (`CCArea::UpdateTimerAndEffects` 0x0067A050), the cursor back to 0 after the last.

use paragon_core::{EffectData, Functions, ObjectType, World, world_update::update_step};

/// A world with two areas of the list "l", the party in the first, the second holding a timed effect that is due.
fn two_areas() -> (World, u32, u32) {
    let mut w = World::default();
    let a = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
    let b = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    w.set_area_lists([("a".into(), "l".into()), ("b".into(), "l".into())]);
    w.enter(a);
    (w, a, b)
}

fn due_effect(w: &mut World, area: u32) {
    w.get_mut(area).unwrap().effects.push(EffectData {
        id: 7,
        ends: Some(0.0),
        ..Default::default()
    });
}

/// 0x006FA766 not taken: the step at the cursor updates that area's effects holder, moves on and answers 1; the step past
/// the last (0x006FA746 taken) resets the cursor and answers 0.
#[test]
fn csarealist_update_step_updates_one_area_per_call_then_wraps() {
    let (mut w, a, b) = two_areas();
    due_effect(&mut w, a);
    due_effect(&mut w, b);
    assert!(update_step(&mut Functions::new(&mut w)));
    assert!(w.get(a).unwrap().effects.is_empty(), "the first area's effect ended");
    assert_eq!(w.get(b).unwrap().effects.len(), 1, "the second waits for its step");
    assert!(update_step(&mut Functions::new(&mut w)));
    assert!(w.get(b).unwrap().effects.is_empty());
    assert!(!update_step(&mut Functions::new(&mut w)), "the pass is over");
    assert_eq!(w.area_cursor, 0);
}

/// 0x005FE200: with no current list nothing is stepped.
#[test]
fn csarealist_update_step_with_no_list_steps_nothing() {
    let mut w = World::default();
    assert!(!update_step(&mut Functions::new(&mut w)));
}
