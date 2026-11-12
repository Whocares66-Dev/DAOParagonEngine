//! The area list in memory: its load builds every area of it (`CSAreaList::LoadAreas` 0x006FABB0), a swap drops them all
//! (`CSAreaList::~CSAreaList` 0x006FBEE0), and `CSAreaList::UpdateStep` (0x006FA700) updates one area of it a frame, its
//! effects holder (`CCArea::UpdateTimerAndEffects` 0x0067A050), the cursor back to 0 after the last.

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

/// A campaign of two lists, "l" holding a, b and c in the tree's order and "m" holding d, the party in a, which alone is built.
fn campaign() -> (World, u32) {
    let mut w = World::default();
    let areas = [("a", "l"), ("b", "l"), ("c", "l"), ("d", "m")];
    w.list_order =
        paragon_core::transition::ListOrder(areas.iter().map(|(a, l)| (a.to_string(), l.to_string())).collect());
    w.set_area_lists(areas.iter().map(|(a, l)| (a.to_string(), l.to_string())));
    let a = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
    paragon_core::area_rules::enter_area(&mut w, a);
    (w, a)
}

/// `CSAreaList::LoadAreas` (0x006FABB0) makes every area of the list, in its read order, and not one already made (the
/// "already loaded" branch at 0x006FAD9C).
#[test]
fn csarealist_load_areas_0x006fabb0_builds_the_lists_other_areas_in_order() {
    let (mut w, _) = campaign();
    assert_eq!(paragon_core::transition::areas_to_build(&w), ["b", "c"]);
    w.add(ObjectType::Area, "B", "b", w.module(), [0.0; 3]);
    assert_eq!(
        paragon_core::transition::areas_to_build(&w),
        ["c"],
        "an area is found by its tag without case"
    );
}

/// With every area of the list built, GetObjectByTag finds an object of an area the party has not entered: the tag index
/// holds every area of the list in memory and their objects (`World::by_tag`).
#[test]
fn an_object_of_an_area_of_the_list_not_entered_is_found_by_tag() {
    let (mut w, _) = campaign();
    let b = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    let d = w.add(ObjectType::Area, "d", "d", w.module(), [0.0; 3]);
    let in_b = w.add(ObjectType::Creature, "keeper", "keeper", b, [0.0; 3]);
    w.add(ObjectType::Creature, "far", "far", d, [0.0; 3]);
    assert_eq!(w.by_tag("keeper", 0), Some(in_b));
    assert_eq!(w.by_tag("far", 0), None, "another list's object is not in the index");
}

/// The light loading (state 5, 0x006C7080 finding the target in the list in memory) lets no area go: the area left is kept.
#[test]
fn a_transition_within_the_list_lets_no_area_go_0x006c7080() {
    let (mut w, _) = campaign();
    w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    assert!(paragon_core::transition::areas_to_let_go(&w, "b").is_empty());
}

/// A swap to another list drops the list (`CCModule::DropAreaList`), whose destructor destroys every area of it
/// (`CSAreaList::~CSAreaList` 0x006FBEE0), the ones the party never entered too.
#[test]
fn a_swap_lets_go_every_area_of_the_list_0x006fbee0() {
    let (mut w, a) = campaign();
    let b = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    assert_eq!(paragon_core::transition::areas_to_let_go(&w, "d"), [a, b]);
}

/// With no list known (a level shown alone), the area the hero is in alone is let go.
#[test]
fn with_no_list_the_area_the_hero_is_in_is_let_go() {
    let mut w = World::default();
    let a = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
    w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    paragon_core::area_rules::enter_area(&mut w, a);
    assert_eq!(paragon_core::transition::areas_to_let_go(&w, "b"), [a]);
}
