use super::*;
use std::cell::RefCell;

/// `CloseScreen` 0x00523FF0 stops the scene's movie (0x0052402D) before it removes it (0x00524059).
#[test]
fn close_screen_0x00523ff0_stops_the_movie_then_removes_it() {
    let calls = close_screen(true, true, || false);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], CloseCall::Stop);
    assert!(matches!(calls[1], CloseCall::Remove { .. }));
}

/// 0x00523FF0: the stop is `StopMovie`'s whole work on the movie found: a held button let go, the move off, the
/// scene's `FinishSceneFromGame` and the movie finished, before the removal makes the manager let it go.
#[test]
fn close_screen_0x00523ff0_stop_finishes_the_scene_and_removal_lets_it_go() {
    let shown = MovieInfo {
        flags: 0,
        state: STATE_SHOWN,
    };
    let mut p = Pointer::default();
    p.send_mouse_moves((5, 5), vec![0, 1], &[shown, shown], [false; 3]);
    for call in close_screen(true, true, || false) {
        match call {
            CloseCall::Stop => assert_eq!(
                stop_movie(true, 0x01, (5, 5)),
                vec![
                    StopCall::Up { button: 0, at: (5, 5) },
                    StopCall::Move(OFF_SCREEN),
                    StopCall::Invoke,
                    StopCall::Finished,
                ]
            ),
            CloseCall::Remove { .. } => p.forget(1),
        }
    }
    assert_eq!(p.hits(), [0]);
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

/// 0x00523FF0: the definition is erased unless the scene's id is among the cached (the flag set to 1 at 0x0052403A
/// and cleared at 0x00524048 when `VectorContains` finds it).
#[test]
fn close_screen_0x00523ff0_keeps_a_cached_scenes_definition() {
    assert_eq!(
        close_screen(true, true, || true)[1],
        CloseCall::Remove {
            erase_definition: false
        }
    );
    assert_eq!(
        close_screen(true, true, || false)[1],
        CloseCall::Remove { erase_definition: true }
    );
}

/// `StopMovie` 0x00511940 with no movie found: the branch at 0x00511952 skips everything, whatever is held and
/// wherever the pointer is.
#[test]
fn stop_movie_does_nothing_without_a_movie() {
    assert!(stop_movie(false, 0, (5, 6)).is_empty());
    assert!(stop_movie(false, 0x11 | 0x22 | 0x44, (5, 6)).is_empty());
    assert!(stop_movie(false, 0x01, OUTSIDE).is_empty());
}

/// The button calls `stop_movie` gives for a held mask, on a movie found.
fn stop_ups(mask: u8) -> Vec<u8> {
    stop_movie(true, mask, (5, 6))
        .into_iter()
        .filter_map(|c| match c {
            StopCall::Up { button, .. } => Some(button),
            _ => None,
        })
        .collect()
}

/// 0x00511940 with no button held: `SyncButtons` with all three up (the PUSH 0s at 0x00511966-0x0051196A) makes no
/// call, and `FinishSceneFromGame` (0x00511975) runs all the same.
#[test]
fn stop_movie_with_nothing_held_makes_no_button_call() {
    assert_eq!(
        stop_movie(true, 0, (7, 8)),
        vec![StopCall::Move(OFF_SCREEN), StopCall::Invoke, StopCall::Finished]
    );
}

/// 0x00511940 releases a held button, by its plain bit or its double-click bit (the masks 0x11, 0x44, 0x22 of
/// `SyncButtons` 0x00518BD0), and presses none: the one button call is a release.
#[test]
fn stop_movie_releases_a_held_button_and_presses_none() {
    assert_eq!(stop_ups(0x01), vec![0]);
    assert_eq!(stop_ups(0x10), vec![0]);
    assert_eq!(stop_ups(0x02), vec![1]);
    assert_eq!(stop_ups(0x20), vec![1]);
    assert_eq!(stop_ups(0x04), vec![2]);
    assert_eq!(stop_ups(0x40), vec![2]);
    // Nothing but the release comes before the scene's finish.
    assert_eq!(stop_movie(true, 0x02, (5, 6)).len(), 4);
}

/// 0x00511940 with several buttons held releases one only, the first in `SyncButtons`' order (left 0, middle 2,
/// right 1): the mask is read anew for each button (0x00518BF1, 0x00518C1A, 0x00518C48) and `MouseUp` 0x00518A50
/// has cleared the whole of it (0x00518B24, 0x00518BAC).
#[test]
fn stop_movie_releases_only_the_first_of_several_held_buttons() {
    assert_eq!(stop_ups(0x01 | 0x02 | 0x04), vec![0]);
    assert_eq!(stop_ups(0x10 | 0x20 | 0x40), vec![0]);
    assert_eq!(stop_ups(0x01 | 0x20), vec![0]);
    // Middle is tested before right.
    assert_eq!(stop_ups(0x02 | 0x04), vec![2]);
    assert_eq!(stop_ups(0x20 | 0x40), vec![2]);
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
        stop_movie(true, 0x01, inside)[0],
        StopCall::Up {
            button: 0,
            at: (50, 50)
        }
    );
    let outside = mouse_to_viewport((99, 60), Some(view));
    assert_eq!(
        stop_movie(true, 0x02, outside)[0],
        StopCall::Up { button: 1, at: OUTSIDE }
    );
}

/// 0x00511940: the release (0x0051196E) comes before `FinishSceneFromGame` (0x00511975), whose move to `OFF_SCREEN`
/// (0x00518CE7) comes before the invoke (0x00518CFB), and the state set to finished (0x00518D06) is last.
#[test]
fn stop_movie_releases_then_finishes_the_scene() {
    assert_eq!(
        stop_movie(true, 0x01 | 0x40, (7, 8)),
        vec![
            StopCall::Up { button: 0, at: (7, 8) },
            StopCall::Move(OFF_SCREEN),
            StopCall::Invoke,
            StopCall::Finished,
        ]
    );
}

/// `GuiMovie::FinishSceneFromGame` 0x00518CD0 first sends the move at (0, 0) with inside false
/// (0x00518CD7-0x00518CE7), which `SendMouseMove` 0x00518860 sends off the movie: the first of its calls is the
/// move to `OFF_SCREEN`, whatever the pointer is.
#[test]
fn finish_scene_from_game_0x00518cd0_moves_off_the_movie_first() {
    assert_eq!(mouse_move_target((0, 0), false, STATE_SHOWN), OFF_SCREEN);
    assert_eq!(stop_movie(true, 0, (7, 8))[0], StopCall::Move(OFF_SCREEN));
    assert_eq!(finish_scene(0x01).1, OFF_SCREEN);
}

/// 0x00518CD0 invokes `_root.FinishSceneFromGame` (0x00518CFB) after the move (0x00518CE7).
#[test]
fn finish_scene_from_game_0x00518cd0_invokes_after_the_move() {
    let calls = stop_movie(true, 0, (7, 8));
    let moved = calls.iter().position(|c| *c == StopCall::Move(OFF_SCREEN)).unwrap();
    let invoked = calls.iter().position(|c| *c == StopCall::Invoke).unwrap();
    assert!(moved < invoked);
    assert_eq!(calls.iter().filter(|c| **c == StopCall::Invoke).count(), 1);
}

/// 0x00518CD0 clears the movie's outro byte (+0x101, 0x00518D00): a movie whose outro was played finds it unplayed.
#[test]
fn finish_scene_from_game_0x00518cd0_clears_the_outro_byte() {
    let (mut outro_played, mut finished) = (true, false);
    finish_scene_from_game(&mut outro_played, &mut finished);
    assert!(!outro_played);
}

/// 0x00518CD0 sets the state to `STATE_FINISHED` last (0x00518D06), after the invoke; the manager's moves then go
/// to `OFF_SCREEN` (`SendMouseMove` 0x00518860), the pointer inside or not.
#[test]
fn finish_scene_from_game_0x00518cd0_sets_the_state_finished_last() {
    let calls = stop_movie(true, 0x01, (7, 8));
    assert_eq!(calls.last(), Some(&StopCall::Finished));
    assert_eq!(calls[calls.len() - 2], StopCall::Invoke);
    let (mut outro_played, mut finished) = (false, false);
    finish_scene_from_game(&mut outro_played, &mut finished);
    assert!(finished);
    assert_eq!(mouse_move_target((9, 9), true, STATE_FINISHED), OFF_SCREEN);
    assert_eq!(mouse_move_target((9, 9), false, STATE_FINISHED), OFF_SCREEN);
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

/// `GuiMovie::MouseUp` 0x00518A50: with the button's double-click bit in the held mask (0x00518A98), the double
/// click's up, numbered button + `DOUBLE_CLICK` (0x00518ABB), is sent first, then the plain one.
#[test]
fn mouse_up_0x00518a50_sends_the_double_clicks_up_first() {
    assert_eq!(mouse_up(0, 1 << DOUBLE_CLICK), vec![DOUBLE_CLICK, 0]);
    assert_eq!(mouse_up(1, 1 << (1 + DOUBLE_CLICK)), vec![1 + DOUBLE_CLICK, 1]);
    assert_eq!(
        mouse_up(2, held_mask([false; 3], [false, false, true])),
        vec![2 + DOUBLE_CLICK, 2]
    );
    assert_eq!(mouse_up(0, held_mask([true; 3], [true; 3])), vec![DOUBLE_CLICK, 0]);
}

/// 0x00518A50: without the button's own double-click bit the test at 0x00518A98 jumps to 0x00518B27 and no
/// double-click up is sent; another button's double-click bit does not count.
#[test]
fn mouse_up_0x00518a50_sends_no_double_up_without_its_bit() {
    assert_eq!(mouse_up(0, 0x01), vec![0]);
    assert_eq!(mouse_up(0, 0x20 | 0x40), vec![0]);
    assert_eq!(mouse_up(1, 0x10 | 0x02), vec![1]);
    assert_eq!(mouse_up(2, held_mask([false; 3], [true, true, false])), vec![2]);
}

/// 0x00518A50: the plain up is sent whatever the mask holds (0x00518B27), the button's plain bit clear or the whole
/// mask empty too, and it is the last call.
#[test]
fn mouse_up_0x00518a50_plain_up_is_unconditional() {
    for button in 0..3 {
        assert_eq!(mouse_up(button, 0), vec![button]);
        assert_eq!(mouse_up(button, 0x77).last(), Some(&button));
    }
}

/// 0x00518A50 sends its ups at the point the caller gives (0x00518AA1, 0x00518B27): `StopMovie` 0x00511940's
/// release of a held double click is at the pointer in the viewport, not at the origin.
#[test]
fn mouse_up_0x00518a50_is_at_the_callers_point() {
    assert_eq!(
        stop_movie(true, 0x10, (12, 34))[0],
        StopCall::Up {
            button: 0,
            at: (12, 34)
        }
    );
    assert_eq!(
        stop_movie(true, 0x04, (-3, 9))[0],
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
    assert_eq!(mouse_up(1, mask), vec![1 + DOUBLE_CLICK, 1]);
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

/// `GUIJournal`'s constructor (0x007083F0) passes `b` 0xA (0x00708443): the click and the book's backing, nothing
/// else.
#[test]
fn gui_journal_0x007083f0_scene_b_is_click_and_book() {
    assert_eq!(scene_b("journal"), SCENE_B_CLICK | SCENE_B_BOOK);
    assert_eq!(scene_b("journal") & (SCENE_B_WORLD_OFF | SCENE_B_OUTRO), 0);
}

/// `GUISkills::GUISkills` (0x0072FD10) passes b 0xA (0x0072FD62): the click and the book's backing, no world switch
/// and no outro. The scene plays the movie `abilities` its show gives it (0x0072FBB0), so that movie carries the b;
/// the file the constructor names, `skills`, is never a movie and has none.
#[test]
fn gui_skills_0x0072fd10_b_is_click_and_book_on_the_abilities_movie() {
    assert_eq!(scene_b("abilities"), SCENE_B_CLICK | SCENE_B_BOOK);
    assert_eq!(scene_b("abilities") & (SCENE_B_WORLD_OFF | SCENE_B_OUTRO), 0);
    assert_eq!(scene_b("skills"), 0);
}

/// `GUISkills::GUISkills` (0x0072FD10) passes flags 4 (0x0072FD60): not modal, and not run while the loading task
/// runs.
#[test]
fn gui_skills_0x0072fd10_flags_are_4_not_modal_not_loading() {
    assert_eq!(scene_flags("abilities"), 4);
    assert_eq!(scene_flags("abilities") & (FLAG_MODAL | FLAG_LOADING), 0);
    assert!(!runs_in_load(true, scene_flags("abilities")));
    assert!(runs_in_load(false, scene_flags("abilities")));
    assert_eq!(scene_flags("skills"), 0);
}

/// `GUISpellsTalents::GUISpellsTalents` (0x00730080) passes b 0xA (0x007300D2), as GUISkills does (0x0072FD62): the
/// click and the book's backing on the `abilities` movie its show gives it (0x0072FF10), no world switch, no outro.
/// Its constructor names no file (0xADEF14, the empty string), which carries no b.
#[test]
fn gui_spells_talents_0x00730080_b_is_click_and_book_on_the_abilities_movie() {
    assert_eq!(scene_b("abilities"), SCENE_B_CLICK | SCENE_B_BOOK);
    assert_eq!(scene_b("abilities") & (SCENE_B_WORLD_OFF | SCENE_B_OUTRO), 0);
    assert_eq!(scene_b(""), 0);
    assert_eq!(scene_b("spellstalents"), 0);
}

/// `GUISpellsTalents::GUISpellsTalents` (0x00730080) passes flags 4 (0x007300D0): not modal, not run in a load.
#[test]
fn gui_spells_talents_0x00730080_flags_are_4_not_modal_not_loading() {
    assert_eq!(scene_flags("abilities"), 4);
    assert_eq!(scene_flags("abilities") & (FLAG_MODAL | FLAG_LOADING), 0);
    assert!(!runs_in_load(true, scene_flags("abilities")));
    assert!(runs_in_load(false, scene_flags("abilities")));
    assert_eq!(scene_flags(""), 0);
}

/// `GUIPopupLayer::GUIPopupLayer` (0x00709C30) builds its scene with b 0 and flags 0x20 (0x00709C82-0x00709C9B):
/// modal, none of the show's switches.
#[test]
fn the_popup_layer_is_a_modal_scene_with_no_show_switches() {
    assert_eq!(scene_flags("popuplayer"), FLAG_MODAL);
    assert_eq!(scene_b("popuplayer"), 0);
}

/// `GUIScene::GUIScene` 0x00A55AC0 stores its 5th argument, `b`, at +0xA0 as given (0x00A55B4A): the world map's is
/// the 8 `GUIWorldMap` pushes (0x0072ED30), the town loading screen's the 5 `GUILoading` pushes (0x00728A4C), the
/// popup layer's the 0 of EBX (0x00709C84).
#[test]
fn gui_scene_0x00a55ac0_keeps_the_b_it_is_given() {
    assert_eq!(scene_b("worldmap"), SCENE_B_BOOK);
    assert_eq!(scene_b("worldmap"), 8);
    assert_eq!(scene_b("load_town"), SCENE_B_WORLD_OFF | SCENE_B_OUTRO);
    assert_eq!(scene_b("load_town"), 5);
    assert_eq!(scene_b("popuplayer"), 0);
}

/// `GUIScene::GUIScene` 0x00A55AC0 stores its 6th argument, the flags, at +0xA4 as given (0x00A55B59): the world
/// map's 0x10 (0x0072ED2E), the town loading screen's 0x10 (0x00728A4A), the popup layer's 0x20 (0x00709C82).
#[test]
fn gui_scene_0x00a55ac0_keeps_the_flags_it_is_given() {
    assert_eq!(scene_flags("worldmap"), FLAG_LOADING);
    assert_eq!(scene_flags("load_town"), FLAG_LOADING);
    assert_eq!(scene_flags("popuplayer"), FLAG_MODAL);
    assert_eq!(FLAG_LOADING, 0x10);
    assert_eq!(FLAG_MODAL, 0x20);
}

/// `GUIScene::GUIScene` 0x00A55AC0 keeps `b` and the flags apart (+0xA0 and +0xA4): the world map's `b` 8 is not
/// its flags 0x10, and the popup layer's flags 0x20 do not give it a `b`.
#[test]
fn gui_scene_0x00a55ac0_keeps_b_and_the_flags_apart() {
    assert_ne!(u32::from(scene_b("worldmap")), u32::from(scene_flags("worldmap")));
    assert_eq!(scene_b("popuplayer"), 0);
    assert_ne!(scene_flags("popuplayer"), 0);
}

/// `GUIWorldMap::GUIWorldMap` (0x0072ECE0) builds its scene from the name and file "WorldMap" (0x00B153A4, pushed
/// at 0x0072ED0A and 0x0072ED18): the world map's movie has its own flags and b, not the 0 of a movie no scene is
/// built from.
#[test]
fn gui_world_map_0x0072ece0_is_the_worldmap_movies_scene() {
    assert_ne!(scene_flags("worldmap"), 0);
    assert_ne!(scene_b("worldmap"), 0);
    assert_eq!(scene_flags("nosuchmovie"), 0);
    assert_eq!(scene_b("nosuchmovie"), 0);
}

/// 0x0072ECE0 passes flags 0x10 (0x0072ED2E): the loading flag alone, so the world map runs while the loading task
/// runs (it is the screen of a travel's load) and is not modal.
#[test]
fn gui_world_map_0x0072ece0_flags_are_the_loading_flag_alone() {
    assert_eq!(scene_flags("worldmap"), FLAG_LOADING);
    assert_eq!(scene_flags("worldmap") & FLAG_MODAL, 0);
    assert!(runs_in_load(true, scene_flags("worldmap")));
    assert!(runs_in_load(false, scene_flags("worldmap")));
}

/// 0x0072ECE0 passes b 8 (0x0072ED30): the show (0x00A55820) puts the book's backing up, and neither switches the
/// world off nor plays the click.
#[test]
fn gui_world_map_0x0072ece0_b_is_the_book_bit_alone() {
    assert_eq!(scene_b("worldmap"), SCENE_B_BOOK);
    assert_eq!(scene_b("worldmap") & SCENE_B_WORLD_OFF, 0);
    assert_eq!(scene_b("worldmap") & SCENE_B_CLICK, 0);
}

/// 0x0072ECE0's b has no outro bit, so `GUIScene`'s Close (0x00A55910, from `GUIWorldMap::Close` 0x0072EF40) closes
/// the screen at once and the movie is finished, which sends WorldMapClosed: unlike a loading screen with an outro.
#[test]
fn gui_world_map_0x0072ece0_has_no_outro_so_every_close_finishes_it() {
    assert_eq!(scene_b("worldmap") & SCENE_B_OUTRO, 0);
    assert_ne!(scene_b("load_town") & SCENE_B_OUTRO, 0);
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

/// HideMovie 0x00511990: FindMovie 0x00511730 answering no movie (the branch at 0x005119A2) leaves nothing done.
#[test]
fn hide_movie_0x00511990_does_nothing_with_no_movie_found() {
    assert!(hide_movie(false).is_empty());
}

/// HideMovie 0x00511990: the move is sent with the inside flag 0 (0x005119A4), which SendMouseMove 0x00518860 sends
/// to (-999, -999) (0x00518890 to 0x005188FD).
#[test]
fn hide_movie_0x00511990_moves_the_pointer_off_screen() {
    let calls = hide_movie(true);
    assert_eq!(calls.first(), Some(&HideCall::Move((-999, -999))));
    assert_eq!(OFF_SCREEN, (-999, -999));
    let moves = calls.iter().filter(|c| matches!(c, HideCall::Move(_))).count();
    assert_eq!(moves, 1);
}

/// HideMovie 0x00511990 with SendMouseMove 0x00518860: the flag is 0, so the move is off screen whatever the
/// movie's state, a finished movie's too (the state test at 0x00518892 is not reached).
#[test]
fn hide_movie_0x00511990_move_is_the_one_send_mouse_move_makes_of_inside_false() {
    const { assert!(!HIDE_INSIDE) };
    for state in [0, STATE_FINISHED, STATE_SHOWN] {
        assert_eq!(mouse_move_target(HIDE_POINT, HIDE_INSIDE, state), OFF_SCREEN);
    }
    assert_eq!(hide_movie(true)[0], HideCall::Move(OFF_SCREEN));
}

/// HideMovie 0x00511990: one step of 0 seconds (the FLDZ at 0x005119C2, the call at 0x005119D2).
#[test]
fn hide_movie_0x00511990_steps_once_with_zero_time() {
    let steps: Vec<HideCall> = hide_movie(true)
        .into_iter()
        .filter(|c| matches!(c, HideCall::Step(_)))
        .collect();
    assert_eq!(steps, vec![HideCall::Step(0.0)]);
    assert_eq!(HIDE_STEP, 0.0);
}

/// HideMovie 0x00511990: Step is given 0 for the loading task's flag (0x005119C4), so its gate (0x0051ADD3) passes
/// for a scene without the loading flag as for one with it: the step is among the calls with nothing about a load
/// asked.
#[test]
fn hide_movie_0x00511990_steps_whatever_the_scene_and_the_load() {
    assert!(hide_movie(true).contains(&HideCall::Step(HIDE_STEP)));
    assert!(runs_in_load(false, 0));
    assert!(runs_in_load(false, FLAG_MODAL));
    assert!(runs_in_load(false, FLAG_LOADING));
}

/// DeliverTokens 0x00519B00: while the loading task runs, a movie whose scene lacks the loading flag (+0x24 bit
/// 0x10) is given nothing (0x00519B38 jumps past the rounds and the clearing).
#[test]
fn deliver_tokens_0x00519b00_skips_a_scene_without_the_loading_flag_while_loading() {
    assert!(!runs_in_load(true, 0));
    assert!(!runs_in_load(true, FLAG_MODAL));
}

/// DeliverTokens 0x00519B00: with the loading task's flag zero, or a scene with the loading flag, the tokens are
/// delivered.
#[test]
fn deliver_tokens_0x00519b00_delivers_outside_a_load_or_for_a_loading_scene() {
    assert!(runs_in_load(false, 0));
    assert!(runs_in_load(false, FLAG_MODAL));
    assert!(runs_in_load(true, FLAG_LOADING));
    assert!(runs_in_load(true, FLAG_LOADING | FLAG_MODAL));
}

/// HideMovie 0x00511990: the move (0x005119BD), then the step (0x005119D2), then SetActive(false) (0x005119DB), and
/// nothing else: the movie is not finished or closed.
#[test]
fn hide_movie_0x00511990_moves_then_steps_then_makes_inactive() {
    assert_eq!(
        hide_movie(true),
        vec![
            HideCall::Move(OFF_SCREEN),
            HideCall::Step(HIDE_STEP),
            HideCall::Inactive
        ]
    );
}
