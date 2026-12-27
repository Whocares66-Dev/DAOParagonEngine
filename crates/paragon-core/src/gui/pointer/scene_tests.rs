use super::*;
use std::cell::RefCell;

/// `CloseScreen` 0x00523FF0 stops the movie before removing it and only unloads uncached definitions.
#[test]
fn close_screen_stops_then_removes_and_respects_the_cache() {
    for (cached, erase_definition) in [(true, false), (false, true)] {
        assert_eq!(
            close_screen(true, true, || cached),
            [CloseCall::Stop, CloseCall::Remove { erase_definition }]
        );
    }
}

/// 0x00523FF0 does nothing for a name with no scene (0x00524012) or with no `ScaleformManager` (0x0052401D), and
/// then never asks whether the scene is cached.
#[test]
fn close_screen_0x00523ff0_does_nothing_without_a_scene_or_a_manager() {
    let never = || -> bool { panic!("the cached list is read") };
    assert!(close_screen(false, true, never).is_empty());
    assert!(close_screen(true, false, never).is_empty());
    assert!(close_screen(false, false, never).is_empty());
}

fn stop_calls(found: bool, held_mask: u8, at: (i32, i32)) -> Vec<StopCall> {
    let mut calls = Vec::new();
    stop_movie(found.then_some(&mut calls), held_mask, at, Vec::push);
    calls
}

/// `StopMovie` 0x00511940 with no movie found: the branch at 0x00511952 skips everything, whatever is held and
/// wherever the pointer is.
#[test]
fn stop_movie_does_nothing_without_a_movie() {
    assert!(stop_calls(false, 0, (5, 6)).is_empty());
    assert!(stop_calls(false, 0x11 | 0x22 | 0x44, (5, 6)).is_empty());
    assert!(stop_calls(false, 0x01, OUTSIDE).is_empty());
}

/// 0x00511940 with no button held: `SyncButtons` with all three up (the PUSH 0s at 0x00511966-0x0051196A) makes no
/// call, and `FinishSceneFromGame` (0x00511975) runs all the same.
#[test]
fn stop_movie_with_nothing_held_makes_no_button_call() {
    assert_eq!(
        stop_calls(true, 0, (7, 8)),
        vec![StopCall::Move(OFF_SCREEN), StopCall::Invoke, StopCall::Finished]
    );
}

/// `StopMovie` 0x00511940 calls `SyncButtons` 0x00518BD0 with all three up. `MouseUp` 0x00518A50
/// clears the whole mask, so only the first held button (left, middle, right) is released before
/// `FinishSceneFromGame` 0x00518CD0 moves off screen, invokes the scene and marks it finished.
#[test]
fn stop_movie_releases_the_first_held_button_then_finishes_the_scene() {
    for (mask, button) in [
        (0x01, 0),
        (0x10, 0),
        (0x02, 1),
        (0x20, 1),
        (0x04, 2),
        (0x40, 2),
        (0x07, 0),
        (0x70, 0),
        (0x21, 0),
        (0x41, 0),
        (0x06, 2),
        (0x60, 2),
    ] {
        assert_eq!(
            stop_calls(true, mask, (7, 8)),
            [
                StopCall::Up { button, at: (7, 8) },
                StopCall::Move((-999, -999)),
                StopCall::Invoke,
                StopCall::Finished,
            ],
            "held {mask:#x}"
        );
    }
}

/// 0x00511940 releases the button at the pointer in the viewport (`MouseToViewport` 0x00510850 at 0x00511959, its
/// point given at 0x00511965), not at the origin: inside, the raw point less the viewport's corner; outside,
/// `OUTSIDE`.
#[test]
fn stop_movie_releases_at_the_pointer_in_the_viewport() {
    let view = Viewport {
        enabled: true,
        left: 100,
        top: 10,
        width: 800,
        height: 600,
    };
    let inside = mouse_to_viewport((150, 60), Some(view));
    assert_eq!(
        stop_calls(true, 0x01, inside)[0],
        StopCall::Up {
            button: 0,
            at: (50, 50)
        }
    );
    let outside = mouse_to_viewport((99, 60), Some(view));
    assert_eq!(
        stop_calls(true, 0x02, outside)[0],
        StopCall::Up { button: 1, at: OUTSIDE }
    );
}

/// 0x00518CD0 writes the outro byte and the state with no test of what they were (0x00518D00, 0x00518D06).
#[test]
fn finish_scene_from_game_0x00518cd0_writes_whatever_was_there() {
    for outro in [false, true] {
        for done in [false, true] {
            let (mut outro_played, mut finished) = (outro, done);
            finish_scene_from_game(&mut outro_played, &mut finished);
            assert_eq!((outro_played, finished), (false, true));
        }
    }
}

/// `GuiMovie::MouseUp` 0x00518A50 always sends the plain event, preceded by button + 4
/// only when that button's own double-click bit is held.
#[test]
fn mouse_up_sends_only_the_released_buttons_double_click_before_the_plain_up() {
    for (button, mask, events) in [
        (0, 0x10, vec![4, 0]),
        (1, 0x20, vec![5, 1]),
        (2, held_mask([false; 3], [false, false, true]), vec![6, 2]),
        (0, held_mask([true; 3], [true; 3]), vec![4, 0]),
        (0, 0x01, vec![0]),
        (0, 0x60, vec![0]),
        (1, 0x12, vec![1]),
        (2, held_mask([false; 3], [true, true, false]), vec![2]),
    ] {
        assert_eq!(mouse_up(button, mask), events, "button {button} held {mask:#x}");
    }
    for button in 0..3 {
        assert_eq!(mouse_up(button, 0), [button]);
        assert_eq!(mouse_up(button, 0x77), [button + 4, button]);
    }
}

/// 0x00518A50 sends its ups at the point the caller gives (0x00518AA1, 0x00518B27): `StopMovie` 0x00511940's
/// release of a held double click is at the pointer in the viewport, not at the origin.
#[test]
fn mouse_up_0x00518a50_is_at_the_callers_point() {
    assert_eq!(
        stop_calls(true, 0x10, (12, 34))[0],
        StopCall::Up {
            button: 0,
            at: (12, 34)
        }
    );
    assert_eq!(
        stop_calls(true, 0x04, (-3, 9))[0],
        StopCall::Up { button: 2, at: (-3, 9) }
    );
}

/// 0x00518A50 clears the whole held mask, every button's plain and double-click bits (0x00518B24, 0x00518BAC),
/// whichever button is released and whatever was held.
#[test]
fn mouse_up_0x00518a50_clears_the_whole_mask() {
    let (held, double) = after_mouse_up([true, true, true], [true, true, true]);
    assert_eq!(held_mask(held, double), 0);
    let (held, double) = after_mouse_up([false, true, false], [false, false, true]);
    assert_eq!(held_mask(held, double), 0);
    // After the release, a second release finds no double-click bit.
    assert_eq!(mouse_up(0, held_mask(held, double)), vec![0]);
}

/// `SyncButtons` 0x00518BD0 releases a button held by its double-click bit alone (its masks 0x11, 0x44, 0x22 hold
/// both bits), and 0x00518A50 then sends that button's double-click up before the plain one (0x00518A98).
#[test]
fn mouse_up_0x00518a50_from_sync_buttons_releases_a_double_click_hold() {
    let mask = held_mask([false; 3], [false, true, false]);
    assert_eq!(sync_buttons(mask, [false; 3]), vec![ButtonCall::Up(1)]);
    assert_eq!(mouse_up(1, mask), [5, 1]);
}

/// `GuiMovieSet::LayerLess` (0x00510900) orders the set by layer: the book's backing (2) under the inventory's
/// pages (3), which multiply with it, and the navbar (4) over them, so a click on it is the navbar's; the tooltips
/// (8) over all.
#[test]
fn layer_less_0x00510900_puts_the_book_under_the_pages_and_the_navbar_over_them() {
    let mut movies: Vec<String> = ["tooltips", "navbar", "inventory", "bookback", "floatylayer", "minimap"]
        .map(str::to_owned)
        .to_vec();
    in_layer_order(&mut movies);
    assert_eq!(
        movies,
        ["floatylayer", "minimap", "bookback", "inventory", "navbar", "tooltips"]
    );
}

/// The console's battle menu is under the book's pages with the rest of the HUD, and the radial menu over it.
#[test]
fn the_consoles_battle_menu_is_under_the_books_pages() {
    let mut movies: Vec<String> = ["radialquickbar", "battlemenu", "inventory", "bookback", "portraits"]
        .map(str::to_owned)
        .to_vec();
    in_layer_order(&mut movies);
    assert_eq!(
        movies,
        ["battlemenu", "portraits", "bookback", "inventory", "radialquickbar"]
    );
}

/// `GuiMovieSet::Insert` (0x005145C0) puts a movie after those of its layer already there: the sort keeps the
/// list's order within a layer (the quickbar and navbar, opened with the HUD, under the book's front and the item
/// examine, opened later).
#[test]
fn insert_0x005145c0_keeps_the_open_order_within_a_layer() {
    let mut movies: Vec<String> = ["quickbar", "conversation", "navbar", "bookfront", "itemexamine"]
        .map(str::to_owned)
        .to_vec();
    in_layer_order(&mut movies);
    assert_eq!(
        movies,
        ["quickbar", "navbar", "bookfront", "itemexamine", "conversation"]
    );
}

/// `GUISystem::GUISystem` 0x00524240 stores the GUI manager's screen rectangle at +0xF0 (0x00524374), so the first
/// `HasViewportChanged` 0x00523A80 on a screen still that size, windowed, sees no change; a screen that changed
/// since does.
#[test]
fn gui_system_0x00524240_starts_the_viewport_at_the_screen_rect() {
    let mut cache = ViewportCache::gui_system([0, 0, 1280, 720]);
    assert!(!cache.changed([0, 0, 1280, 720], false));
    let mut cache = ViewportCache::gui_system([0, 0, 1280, 720]);
    assert!(cache.changed([0, 0, 1920, 1080], false));
    let mut cache = ViewportCache::gui_system([0, 0, 1280, 720]);
    assert!(cache.changed([0, 0, 1280, 721], false));
}

/// `GUISystem::GUISystem` 0x00524240 clears the fullscreen byte +0x100 (0x00524384) whatever the window's mode: the
/// first `HasViewportChanged` 0x00523A80 in a fullscreen window reports a change on the same rectangle, then none.
#[test]
fn gui_system_0x00524240_starts_the_viewport_windowed() {
    let mut cache = ViewportCache::gui_system([0, 0, 1280, 720]);
    assert!(cache.changed([0, 0, 1280, 720], true));
    assert!(!cache.changed([0, 0, 1280, 720], true));
    assert!(cache.changed([0, 0, 1280, 720], false));
}

/// `GUIScene` 0x00A55AC0 takes behaviour and movie flags separately. Skills and spells both
/// switch to "abilities" on show (0x0072FBB0, 0x0072FF10), so the original names have no movie.
#[test]
fn movies_use_their_scene_constructors_behaviour_and_flags() {
    for (movie, behaviour, flags, during_load) in [
        ("journal", 10, 0, false),      // GUIJournal 0x007083F0
        ("abilities", 10, 4, false),    // GUISkills 0x0072FD10 and GUISpellsTalents 0x00730080
        ("popuplayer", 0, 0x20, false), // GUIPopupLayer 0x00709C30
        ("worldmap", 8, 0x10, true),    // GUIWorldMap 0x0072ECE0
        ("load_town", 5, 0x10, true),   // GUILoading 0x007289F0
        ("skills", 0, 0, false),
        ("spellstalents", 0, 0, false),
        ("", 0, 0, false),
        ("nosuchmovie", 0, 0, false),
    ] {
        assert_eq!(scene_b(movie), behaviour, "{movie}");
        assert_eq!(scene_flags(movie), flags, "{movie}");
        assert_eq!(runs_in_load(true, scene_flags(movie)), during_load, "{movie}");
        assert!(runs_in_load(false, scene_flags(movie)), "{movie}");
    }
}

/// HideMovie 0x00511990: FindMovie 0x00511730 answering no movie (the branch at 0x005119A2) leaves nothing done.
#[test]
fn hide_movie_0x00511990_does_nothing_with_no_movie_found() {
    assert!(hide_movie(false).is_empty());
}

/// `HideMovie` 0x00511990 sends a leave, steps once at zero time, then deactivates the movie.
#[test]
fn hide_movie_moves_off_screen_then_steps_then_makes_inactive() {
    assert_eq!(
        hide_movie(true),
        [HideCall::Move((-999, -999)), HideCall::Step(0.0), HideCall::Inactive]
    );
}

/// `DeliverTokens` 0x00519B00 and `MovieRecord::Step` 0x0051ADA0 gate a loading task on bit 0x10.
#[test]
fn only_loading_scenes_receive_tokens_during_a_load() {
    for (flags, during_load) in [(0, false), (0x20, false), (0x10, true), (0x30, true)] {
        assert!(runs_in_load(false, flags), "flags {flags:#x}");
        assert_eq!(runs_in_load(true, flags), during_load, "flags {flags:#x}");
    }
}

/// 0x00A55A70, the JNZ at 0x00A55A7E taken: an attribute that is not the scene's "Cached" brings no lookup, no read
/// of the attribute and no call.
#[test]
fn gui_scene_on_notified_0x00a55a70_leaves_another_attribute_alone() {
    let asked = RefCell::new(Vec::new());
    let call = gui_scene_on_notified(
        false,
        || {
            asked.borrow_mut().push("cached");
            true
        },
        || {
            asked.borrow_mut().push("id");
            7
        },
    );
    assert_eq!(call, None);
    assert!(asked.borrow().is_empty());
}

/// 0x00A55A70: the id is asked for once (the call at 0x00A55A90) and before the attribute's value is read (the call
/// at 0x00A55A96), which is read once.
#[test]
fn gui_scene_on_notified_0x00a55a70_looks_the_id_up_once_before_reading_cached() {
    for value in [true, false] {
        let asked = RefCell::new(Vec::new());
        gui_scene_on_notified(
            true,
            || {
                asked.borrow_mut().push("cached");
                value
            },
            || {
                asked.borrow_mut().push("id");
                7
            },
        );
        assert_eq!(*asked.borrow(), ["id", "cached"]);
    }
}

/// 0x00A55A70, the JZ at 0x00A55AA6 not taken: "Cached" set calls slot 0x50, CacheScene, with the id the lookup
/// gave (pushed at 0x00A55AA5, which the decompile drops), the -1 of an unknown name too.
#[test]
fn gui_scene_on_notified_0x00a55a70_caches_a_scene_whose_cached_is_set() {
    assert_eq!(gui_scene_on_notified(true, || true, || 7), Some(SceneCache::Cache(7)));
    assert_eq!(gui_scene_on_notified(true, || true, || -1), Some(SceneCache::Cache(-1)));
}

/// 0x00A55A70, the JZ at 0x00A55AA6 taken: "Cached" clear calls slot 0x54, UncacheScene, with the id the lookup
/// gave, the -1 of an unknown name too.
#[test]
fn gui_scene_on_notified_0x00a55a70_uncaches_a_scene_whose_cached_is_clear() {
    assert_eq!(
        gui_scene_on_notified(true, || false, || 7),
        Some(SceneCache::Uncache(7))
    );
    assert_eq!(
        gui_scene_on_notified(true, || false, || -1),
        Some(SceneCache::Uncache(-1))
    );
}
