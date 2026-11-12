//! Contracts of `GameModeExplore`'s small rules, through core's public API (the exe's address in each name).

mod common;

use common::{creature, world};
use paragon_core::{
    CURSOR_ATTACK, CURSOR_INVALID, CURSOR_STANDARD, FLAG_DISABLE_COMBAT, Functions, Interface, KIND_ATTACK,
    KIND_INVALID, creature_cursor_name, perform_use_object, restore_follower_state,
};

/// GameModeExplore::BeginTargeting 0x0070BA30 (0x0070BA69): with the option byte at ClientOptions +0x614 set the order shows
/// "Target Required" (colour 0xFF1493) and begins no aim; with it clear nothing is shown.
#[test]
fn begin_targeting_0x0070ba30_shows_target_required_and_begins_nothing_with_the_option_set() {
    let mut interface = Interface::default();
    assert!(!interface.refuses_targeting(), "the option off: the aim begins");
    assert!(interface.floaties.is_empty());
    interface.target_required = true;
    assert!(interface.refuses_targeting());
    match interface.floaties.as_slice() {
        [paragon_core::FloatyRequest::Status { text, colour }] => {
            assert_eq!(text, "Target Required");
            assert_eq!(*colour, 0x00ff_1493);
        }
        other => panic!("one status message, got {other:?}"),
    }
}

/// GameModeExplore::GetObjectCursorName 0x0070CDA0 (0x0070CE34): with no party object the common effect flags are 0, so an
/// attack shows "attack", where the fold over an empty selection (all ones) would show "standard".
#[test]
fn get_object_cursor_name_0x0070cda0_shows_attack_with_no_party_object() {
    let (w, _) = world();
    // The common world has no party object until a creature joins; the exe's GetParty is then null.
    if w.party() == paragon_core::OBJECT_INVALID {
        assert_eq!(creature_cursor_name(&w, None, 0, KIND_ATTACK), CURSOR_ATTACK);
    }
    assert_eq!(FLAG_DISABLE_COMBAT, 4);
}

/// GameModeExplore::GetObjectCursorName 0x0070CDA0 (0x0070CEC0): kind -1 shows "invalid" only for a creature whose in-party
/// byte (+0x4F8) is clear; a member of the party shows "standard".
#[test]
fn get_object_cursor_name_0x0070cda0_shows_invalid_for_kind_minus_one_outside_the_party() {
    let (mut w, area) = world();
    let outsider = creature(&mut w, area, 0, [0.0; 3]);
    let member = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    restore_follower_state(&mut w, member, 1);
    assert_eq!(creature_cursor_name(&w, None, outsider, KIND_INVALID), CURSOR_INVALID);
    assert_eq!(creature_cursor_name(&w, None, member, KIND_INVALID), CURSOR_STANDARD);
}

/// `GameModeExplore::HandleMessage_PerformUseObjectMessage` 0x0070BC60 (0x0070BC83): `Orders::UseObject` is called with the
/// message's object whatever it is (only -1 is skipped, 0x007F6578): a creature's use of an id that is not in the world is queued as
/// the player's use command, where the app once dropped it before the call.
#[test]
fn perform_use_object_0x0070bc60_forwards_an_object_that_is_not_in_the_world() {
    let (mut w, area) = world();
    let user = creature(&mut w, area, 0, [0.0; 3]);
    perform_use_object(&mut Functions::new(&mut w), user, 0x0BAD_0001, 2);
    let queued = w.get(user).unwrap().commands.back().cloned().expect("a command queued");
    assert_eq!(queued.kind, paragon_core::USE_OBJECT);
    assert_eq!(queued.objects, [0x0BAD_0001]);
    // -1 alone is skipped (0x007F6578).
    let before = w.get(user).unwrap().commands.len();
    perform_use_object(&mut Functions::new(&mut w), user, u32::MAX, 2);
    assert_eq!(w.get(user).unwrap().commands.len(), before);
}

/// AreaObjectsIterator::CollectCandidates 0x007C5430 (0x007C5440, 0x007C5456): with no controlled creature in an area nothing
/// is collected; with one, only the objects of its area.
#[test]
fn area_objects_iterator_collect_candidates_0x007c5430_takes_only_the_controlled_creatures_area() {
    use paragon_core::{AreaObjectsIterator, ObjectType, World, set_selection};
    let mut w = World::default();
    let here = w.add(ObjectType::Area, "here", "here", w.module(), [0.0; 3]);
    let there = w.add(ObjectType::Area, "there", "there", w.module(), [0.0; 3]);
    let near = w.add(ObjectType::Creature, "near", "near", here, [0.0; 3]);
    let far = w.add(ObjectType::Creature, "far", "far", there, [0.0; 3]);
    assert!(AreaObjectsIterator::new(&w).collect_candidates(&w).is_empty());
    set_selection(&mut w, near, false);
    let got = AreaObjectsIterator::new(&w).collect_candidates(&w);
    assert!(got.contains(&near) && !got.contains(&far));
}
