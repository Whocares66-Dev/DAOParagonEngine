use super::super::{BookBack, ConversationView, SaveView};

/// `GUIBookback::Close` (0x00717090) takes scene 0x3B down (the base close, 0x00717093 into 0x00A55910).
#[test]
fn close_0x00717090_takes_the_back_down() {
    let mut b = BookBack::default();
    b.book_shown();
    b.close();
    assert!(!b.back_up);
}

/// The close puts ShowContents (+0xC0) to 0 (0x007170BB), whatever ShowBookContents had set.
#[test]
fn close_0x00717090_hides_the_contents() {
    for contents in [false, true] {
        let mut b = BookBack {
            show_contents: contents,
            back_up: true,
            ..BookBack::default()
        };
        b.close();
        assert!(!b.show_contents);
    }
}

/// The close touches the base close, the blur and +0xC0 alone: ShowBlack (+0xD0) and the front scene 0x3C stay.
#[test]
fn close_0x00717090_leaves_show_black_and_the_front() {
    for (black, front) in [(false, false), (true, true), (true, false), (false, true)] {
        let mut b = BookBack {
            show_contents: true,
            show_black: black,
            front_up: front,
            back_up: true,
        };
        b.close();
        assert_eq!((b.show_black, b.front_up), (black, front));
    }
}

/// `HideBookBack` (0x00717120) runs the close only with ShowBookBack clear: held, the back and its contents stay.
#[test]
fn close_0x00717090_is_reached_from_hide_book_back_only_when_not_held() {
    let up = BookBack {
        show_contents: true,
        back_up: true,
        ..BookBack::default()
    };
    let mut held = up;
    held.hide_book_back(true);
    assert_eq!(held, up);
    let mut let_go = up;
    let_go.hide_book_back(false);
    assert!(!let_go.back_up && !let_go.show_contents);
}

/// A second close leaves the scene and its contents down.
#[test]
fn close_0x00717090_twice_keeps_them_down() {
    let mut b = BookBack {
        show_contents: true,
        back_up: true,
        ..BookBack::default()
    };
    b.close();
    let once = b;
    b.close();
    assert_eq!(b, once);
}

/// The book's scenes follow the messages as the exe's handlers do (0x007170C0, 0x00717100, 0x00717120): the back
/// scene outlives a HideBookBack while a book screen is up, the front is not shown during the world map's
/// destination leg.
#[test]
fn book_scenes_follow_their_messages() {
    let mut b = BookBack::default();
    b.show_book_front(Some(2));
    assert!(!b.front_up);
    b.show_book_front(Some(1));
    assert!(b.front_up);
    b.hide_book_front();
    assert!(!b.front_up);
    b.book_shown();
    b.hide_book_back(true);
    assert!(b.back_up, "ShowBookBack still set: the back stays");
    b.hide_book_back(false);
    assert!(!b.back_up);
    // SetShowBookBack(false) (0x0060B1A0) closes neither scene: only the contents go.
    b.book_shown();
    b.show_contents = true;
    b.book_hidden();
    assert!(b.back_up && b.front_up && !b.show_contents);
}

/// `HideBookFrontMessage` 0x00717100 hides scene 0x3C (the scene manager's slot +0x38) whether or not it was up.
#[test]
fn hide_book_front_message_0x00717100_hides_the_front_scene() {
    for front_up in [false, true] {
        let mut b = BookBack {
            front_up,
            ..BookBack::default()
        };
        b.hide_book_front();
        assert!(!b.front_up, "front_up {front_up}");
    }
}

/// 0x00717100 hides only scene 0x3C: the back (0x3B), ShowContents and ShowBlack stay as they were.
#[test]
fn hide_book_front_message_0x00717100_leaves_the_back_and_its_attributes() {
    for (back_up, show_contents, show_black) in [(true, true, true), (false, false, false), (true, false, true)] {
        let mut b = BookBack {
            show_contents,
            show_black,
            front_up: true,
            back_up,
        };
        b.hide_book_front();
        assert_eq!(
            b,
            BookBack {
                show_contents,
                show_black,
                front_up: false,
                back_up
            }
        );
    }
}

/// `~GUIBookback` (0x00717150) only releases the scene: its two attributes ShowContents (+0xC0) and ShowBlack
/// (+0xD0) and its GUIScene base go, with nothing done on the way. The scene's state has nothing to release and
/// nothing that outlives it. Its scalar deleting destructor (0x00717510) and that destructor's adjustor thunks for
/// its other bases (0x00717200, `this` - 0x8; 0x007171E0, `this` - 0x1C; 0x007171F0, `this` - 0x20) run that same
/// destructor on the whole object, whichever base it is destroyed through.
#[test]
fn the_bookback_scene_goes_with_nothing_left_behind() {
    assert!(!std::mem::needs_drop::<BookBack>());
}

/// `GUIBookback::GetClassInfo` (0x00717210) returns the same single record (0x00C082EC) on every call, from any
/// bookback. That record belongs to the bookback and to no other scene.
#[test]
fn every_bookback_is_of_the_one_bookback_class() {
    use std::any::{Any, TypeId};
    let shown = {
        let mut b = BookBack::default();
        b.book_shown();
        b
    };
    let fresh = BookBack::default();
    assert_eq!(shown.type_id(), fresh.type_id());
    assert_eq!(shown.type_id(), TypeId::of::<BookBack>());
    assert_ne!(TypeId::of::<BookBack>(), TypeId::of::<SaveView>());
    assert_ne!(TypeId::of::<BookBack>(), TypeId::of::<ConversationView>());
}

/// `GUIBookback::GetClassInfo` (0x00717210) names `GUIScene::GetClassInfo` (0x00619AF0) as its parent, so a
/// bookback is a scene. It is shown and hidden as a scene (scene 0x3B): a book screen puts it up, and the movie's
/// `HideBookBack` (0x00717120) takes it down once the book has gone.
#[test]
fn a_bookback_is_a_scene_shown_and_hidden_as_one() {
    let mut b = BookBack::default();
    assert!(!b.back_up);
    b.book_shown();
    assert!(b.back_up);
    b.hide_book_back(false);
    assert!(!b.back_up);
}

/// `GUIBookback::GUIBookback` (0x007178B0) makes ShowContents (+0xC0) and ShowBlack (+0xD0) from a zeroed byte
/// (0x00717963, 0x00717977): a new bookback has both false. It makes it a scene through `GUIScene` (0x00A55AC0),
/// which starts it not shown: neither the back (0x3B) nor the front (0x3C) is up until a book screen shows them.
#[test]
fn gui_bookback_0x007178b0_starts_with_both_attributes_false_and_neither_scene_up() {
    let mut b = BookBack::default();
    assert!(!b.show_contents, "ShowContents false");
    assert!(!b.show_black, "ShowBlack false");
    assert!(!b.back_up, "scene 0x3B down");
    assert!(!b.front_up, "scene 0x3C down");
    b.book_shown();
    assert!(b.back_up && b.front_up, "a book screen shows both");
}

/// `HideBookBackMessage` (0x00717120): `GetShowBookBack` (slot 0x68, 0x00717130) false, so scene 0x3B is hidden
/// (slot 0x38 with 0x3B, 0x00717147). A shown scene is closed (`CloseScene` 0x00606650 into `GUIBookback::Close`
/// 0x00717090), which puts ShowContents to 0 too (0x007170BB); ShowBlack and the front stay.
#[test]
fn hide_book_back_message_0x00717120_hides_the_back_when_show_book_back_is_clear() {
    for (show_contents, show_black, front_up) in [(false, false, false), (true, true, true), (true, false, true)] {
        let mut b = BookBack {
            show_contents,
            show_black,
            front_up,
            back_up: true,
        };
        b.hide_book_back(false);
        assert_eq!(
            b,
            BookBack {
                show_contents: false,
                show_black,
                front_up,
                back_up: false
            }
        );
    }
}

/// The hide of a back that is not shown runs no close (`CloseScene` 0x00606650 tests +0xBC and +0xBD, 0x00606665 to
/// 0x00606675): `GUIBookback::Close` (0x00717090) is not reached and ShowContents stays as it was.
#[test]
fn close_0x00717090_is_not_run_by_the_hide_of_a_back_already_down() {
    for show_contents in [false, true] {
        let down = BookBack {
            show_contents,
            show_black: true,
            front_up: true,
            back_up: false,
        };
        let mut b = down;
        b.hide_book_back(false);
        assert_eq!(b, down);
    }
}

/// `HideBookBackMessage` (0x00717120): `GetShowBookBack` true jumps past the hide (JNZ at 0x00717134): nothing
/// changes, a shown back stays shown and a hidden one stays hidden.
#[test]
fn hide_book_back_message_0x00717120_leaves_everything_while_show_book_back_is_set() {
    for (show_contents, show_black, front_up, back_up) in [
        (false, false, false, true),
        (true, true, true, true),
        (false, true, false, false),
    ] {
        let before = BookBack {
            show_contents,
            show_black,
            front_up,
            back_up,
        };
        let mut b = before;
        b.hide_book_back(true);
        assert_eq!(b, before);
    }
}

/// `GUIBookback`'s scalar deleting destructor (0x00717510, through `~GUIBookback` 0x00717150) destroys only its own
/// object's ShowContents (+0xC0) and ShowBlack (+0xD0); the copy constructor (0x00717240) copies both (0x00717276,
/// 0x00717288), set or not, and only reads its const source; `GUIBookback::Clone` (0x007174A0) makes a new object
/// by it: the copy carries both attributes as the original holds them, and setting either on one leaves the other
/// as it was.
#[test]
fn a_cloned_bookback_carries_both_attributes_and_is_its_own_object() {
    for (contents, black) in [(false, false), (true, false), (false, true), (true, true)] {
        let original = BookBack {
            show_contents: contents,
            show_black: black,
            ..BookBack::default()
        };
        let mut copy = original;
        assert_eq!(
            (copy.show_contents, copy.show_black),
            (contents, black),
            "{contents} {black}"
        );
        copy.show_contents = !contents;
        copy.show_black = !black;
        assert_eq!((copy.show_contents, copy.show_black), (!contents, !black));
        assert_eq!(
            (original.show_contents, original.show_black),
            (contents, black),
            "{contents} {black}"
        );
    }
}

/// `GUIBookback::SetShowBlack` (0x00716A00) sets ShowBlack (+0xD0) and `SetShowContents` (0x00716A20) ShowContents
/// (+0xC0) to the value given, whatever it held, from false at the constructor (0x007178B0): on and off, and the
/// same value twice keeps it. Each touches its byte alone: the other and the two book scenes stay as they were.
#[test]
fn set_show_black_0x00716a00_and_set_show_contents_0x00716a20_set_their_attribute_alone() {
    let fresh = BookBack::default();
    assert!(!fresh.show_black && !fresh.show_contents);
    for (contents, black, front, back) in [
        (false, false, false, false),
        (true, true, true, true),
        (true, false, false, true),
        (false, true, true, false),
    ] {
        let before = BookBack {
            show_contents: contents,
            show_black: black,
            front_up: front,
            back_up: back,
        };
        for value in [true, true, false, false, true] {
            let mut b = before;
            b.show_black = value;
            assert_eq!(
                b,
                BookBack {
                    show_black: value,
                    ..before
                }
            );
            let mut b = before;
            b.show_contents = value;
            assert_eq!(
                b,
                BookBack {
                    show_contents: value,
                    ..before
                }
            );
        }
    }
}

/// Its caller `SetShowBookBack(false)` (0x0060B1A0) calls it with false: the contents go, ShowBlack and the scenes
/// stay.
#[test]
fn set_show_contents_0x00716a20_false_from_the_books_going() {
    let mut b = BookBack {
        show_contents: true,
        show_black: true,
        front_up: true,
        back_up: true,
    };
    b.book_hidden();
    assert_eq!(
        b,
        BookBack {
            show_contents: false,
            show_black: true,
            front_up: true,
            back_up: true,
        }
    );
    b.book_hidden();
    assert!(!b.show_contents, "false again stays false");
}

/// `HandleMessage_ShowBookFrontMessage` (0x007170C0) with no world map (GetWorldMap null, 0x007170CD) shows scene
/// 0x3C.
#[test]
fn show_book_front_message_0x007170c0_shows_the_front_with_no_world_map() {
    let mut b = BookBack::default();
    b.show_book_front(None);
    assert!(b.front_up);
    b.show_book_front(None);
    assert!(b.front_up, "shown again stays shown");
}

/// A world map whose travel state is not 2 (0x007170D9 not taken) lets the front show: 0, 1 and any other.
#[test]
fn show_book_front_message_0x007170c0_shows_the_front_unless_travel_state_two() {
    for state in [0, 1, 3, 255] {
        let mut b = BookBack::default();
        b.show_book_front(Some(state));
        assert!(b.front_up, "travel state {state}");
    }
}

/// Travel state 2 (on the way to the destination, the jump to 0x007170EF) skips the scene call: the front stays as
/// it was, up or down.
#[test]
fn show_book_front_message_0x007170c0_leaves_the_front_during_travel_state_two() {
    for front_up in [false, true] {
        let mut b = BookBack {
            front_up,
            ..Default::default()
        };
        b.show_book_front(Some(
            crate::world::worldmap::journey::TravelState::ToDestination.number(),
        ));
        assert_eq!(b.front_up, front_up);
    }
}

/// Only scene 0x3C is shown (0x007170EB): the back, ShowContents and ShowBlack stay as they were.
#[test]
fn show_book_front_message_0x007170c0_touches_the_front_alone() {
    for (contents, black, back) in [
        (false, false, false),
        (true, true, true),
        (true, false, true),
        (false, true, false),
    ] {
        let mut b = BookBack {
            show_contents: contents,
            show_black: black,
            front_up: false,
            back_up: back,
        };
        b.show_book_front(Some(0));
        assert_eq!(
            b,
            BookBack {
                show_contents: contents,
                show_black: black,
                front_up: true,
                back_up: back,
            }
        );
    }
}
