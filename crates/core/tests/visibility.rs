//! Contracts of what a cut shows and hides, through core's public API (DAOLib dev/EFFECTS.md "room-shown byte", CUTSCENES.md;
//! the exe's address in each name). A refactor that breaks one changes what a cut draws.

use paragon_core::{ObjectType, resume_after_cutscene, set_shown_in_room, shown_in_room, suspend_for_cutscene};

mod common;

/// CCArea::SuspendForCutscene 0x0067C980 and ResumeAfterCutscene 0x0067CAD0: a cut hides the party and stops its automatic
/// showing (so the creature update does not turn it on from its room); the release shows everyone and gives the showing back.
#[test]
fn suspend_hides_the_party_and_resume_restores_it() {
    let (mut w, area) = common::world();
    let hero = w.hero();
    set_shown_in_room(&mut w, hero, true);
    suspend_for_cutscene(&mut w, area, true);
    assert!(!shown_in_room(&w, hero), "a party member's flag is turned off");
    assert!(
        !paragon_core::refresh_shown_in_room(&mut w, hero, Some(0.0)),
        "and the creature update no longer makes it from its room"
    );
    assert!(!shown_in_room(&w, hero));
    resume_after_cutscene(&mut w, area);
    assert!(shown_in_room(&w, hero), "the resume shows it");
    set_shown_in_room(&mut w, hero, false);
    assert!(
        paragon_core::refresh_shown_in_room(&mut w, hero, Some(0.0)),
        "and the automatic showing is back"
    );
}

/// CCArea::SuspendForCutscene 0x0067C980: an object outside the party takes the argument the cut player passes; objects of
/// another area are not touched.
#[test]
fn suspend_gives_a_non_party_object_the_argument() {
    let (mut w, area) = common::world();
    let other_area = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    let c = common::creature(&mut w, area, 1, [0.0; 3]);
    let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
    let far = common::creature(&mut w, other_area, 1, [0.0; 3]);
    suspend_for_cutscene(&mut w, area, true);
    assert!(shown_in_room(&w, c) && shown_in_room(&w, p));
    assert!(!shown_in_room(&w, far));
    suspend_for_cutscene(&mut w, area, false);
    assert!(!shown_in_room(&w, c) && !shown_in_room(&w, p));
}

/// CCObject::SetVisibilityImmediate 0x00695C20, from CCPlaceable::SetIsBodyBag 0x0074BD70: a body bag is hidden and one
/// unflagged shown, the alpha set at once.
#[test]
fn set_is_body_bag_0x0074bd70_hides_and_shows_at_once() {
    let (mut w, area) = common::world();
    let p = w.add(ObjectType::Placeable, "bag", "bag", area, [0.0; 3]);
    paragon_core::set_is_body_bag(&mut w, p, 1);
    assert_eq!(paragon_core::scene_alpha(&w, p), 0.0);
    paragon_core::set_is_body_bag(&mut w, p, 0);
    assert_eq!(paragon_core::scene_alpha(&w, p), 1.0);
}
