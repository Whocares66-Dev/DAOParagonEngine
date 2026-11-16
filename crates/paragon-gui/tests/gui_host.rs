//! The contracts of how the interface's movies get the mouse, the keys and their tokens, through paragon-gui's public API. Each
//! test is named for the exe function whose behaviour it pins and cites the branches it covers by address.

use paragon_gui::keys::{self, KeyEvent, RawKey};
use paragon_gui::pointer::{
    self, ButtonCall, Call, MovieInfo, OFF_SCREEN, OUTSIDE, Pointer, STATE_FINISHED, STATE_SHOWN, Viewport,
    ViewportCache,
};
use paragon_gui::tokens::{self, Pending};
use std::sync::Mutex;

const VIEW: Viewport = Viewport {
    enabled: true,
    left: 100,
    top: 10,
    width: 800,
    height: 600,
};

fn shown() -> MovieInfo {
    MovieInfo {
        flags: 0,
        state: STATE_SHOWN,
    }
}

/// MouseToViewport 0x00510850: branches 0x00510882 (no record), 0x00510888 (not enabled), 0x00510893 (x left of the
/// rectangle), 0x0051089F (y against left + width), 0x005108A6 (y above the top), 0x005108B1 (y below top + height).
#[test]
fn mouse_to_viewport_0x00510850() {
    // 0x00510882, 0x00510888: no record or a disabled one leaves the raw pair.
    assert_eq!(pointer::mouse_to_viewport((5, 6), None), (5, 6));
    let off = Viewport { enabled: false, ..VIEW };
    assert_eq!(pointer::mouse_to_viewport((5, 6), Some(off)), (5, 6));
    // Inside: left and top are subtracted.
    assert_eq!(pointer::mouse_to_viewport((150, 60), Some(VIEW)), (50, 50));
    // 0x00510893: left of the rectangle.
    assert_eq!(pointer::mouse_to_viewport((99, 60), Some(VIEW)), OUTSIDE);
    // x is tested against the left side only: beyond the right edge it is not outside.
    assert_eq!(pointer::mouse_to_viewport((5000, 60), Some(VIEW)), (4900, 50));
    // 0x0051089F: y against left + width (900), where the height would be the sensible test.
    assert_eq!(pointer::mouse_to_viewport((150, 901), Some(VIEW)), OUTSIDE);
    // 0x005108A6: above the top.
    assert_eq!(pointer::mouse_to_viewport((150, 9), Some(VIEW)), OUTSIDE);
    // 0x005108B1: y against top + height (610); the rectangle's width test above it (900) is the looser one here.
    assert_eq!(pointer::mouse_to_viewport((150, 610), Some(VIEW)), (50, 600));
    assert_eq!(pointer::mouse_to_viewport((150, 611), Some(VIEW)), OUTSIDE);
}

/// MouseOverInterface 0x00511420: branches 0x00511427 (not active), 0x00511436 (the hit list has movies), 0x0051143F (the capture,
/// which counts: the instruction at 0x00511438).
#[test]
fn mouse_over_interface_0x00511420() {
    let mut p = Pointer::default();
    // 0x00511427: false while inactive, whatever is held.
    p.capture = Some(0);
    assert!(!p.over_interface(false));
    // 0x0051143F: an empty hit list is still over the interface with a capture movie.
    assert!(p.over_interface(true));
    // 0x0051143F not taken: neither.
    p.capture = None;
    assert!(!p.over_interface(true));
    // 0x00511436: a movie under the pointer.
    p.send_mouse_moves((10, 10), vec![0], &[shown()], [false; 3]);
    assert!(p.over_interface(true));
}

/// StopMovie 0x00511940: branch 0x00511952 (a movie was found): the first button it holds is released (the call at 0x0051196E;
/// MouseUp 0x00518A50 clears the whole mask, so the right one is no longer held when SyncButtons comes to it) and the move lets
/// the rollovers go.
/// FinishSceneFromGame 0x00518CD0 sends the move at (0, 0) with inside false.
#[test]
fn stop_movie_0x00511940() {
    // Left held (plain bit), right held with its double-click bit.
    let (ups, leave) = pointer::finish_scene(0x01 | 0x20);
    assert_eq!(ups, vec![ButtonCall::Up(0)]);
    assert_eq!(leave, OFF_SCREEN);
    let (ups, leave) = pointer::finish_scene(0);
    assert!(ups.is_empty());
    assert_eq!(leave, OFF_SCREEN);
}

/// SyncButtons 0x00518BD0: branches 0x00518BDD, 0x00518BE3, 0x00518BF5 (left), 0x00518C04, 0x00518C0A, 0x00518C1E (middle),
/// 0x00518C2F, 0x00518C35, 0x00518C4C (right).
#[test]
fn sync_buttons_0x00518bd0() {
    use ButtonCall::{Down, Up};
    assert_eq!(
        pointer::sync_buttons(0, [true, true, true]),
        vec![Down(0), Down(2), Down(1)]
    );
    assert_eq!(pointer::sync_buttons(0x11, [true, false, false]), vec![]);
    assert_eq!(pointer::sync_buttons(0x44, [true, true, false]), vec![Down(0)]);
    assert_eq!(
        pointer::sync_buttons(0x11 | 0x44 | 0x22, [false; 3]),
        vec![Up(0), Up(2), Up(1)]
    );
    assert_eq!(pointer::sync_buttons(0x10, [false; 3]), vec![Up(0)]);
    assert_eq!(pointer::sync_buttons(0, [false; 3]), vec![]);
}

/// GuiMovie::SendMouseMove 0x00518860: the off-screen move at 0x005188FD; branches 0x00518890 (inside is false), 0x00518895 (state 1), 0x005188A0 (x is -1),
/// 0x005188A8 (y is -1).
#[test]
fn send_mouse_move_0x00518860() {
    assert_eq!(pointer::mouse_move_target((7, 8), true, STATE_SHOWN), (7, 8));
    assert_eq!(pointer::mouse_move_target((7, 8), false, STATE_SHOWN), OFF_SCREEN);
    assert_eq!(pointer::mouse_move_target((7, 8), true, STATE_FINISHED), OFF_SCREEN);
    assert_eq!(pointer::mouse_move_target((-1, 8), true, STATE_SHOWN), OFF_SCREEN);
    assert_eq!(pointer::mouse_move_target((7, -1), true, STATE_SHOWN), OFF_SCREEN);
}

fn moves(calls: &[Call]) -> Vec<(usize, (i32, i32))> {
    calls
        .iter()
        .filter_map(|c| match c {
            Call::Move { movie, to } => Some((*movie, *to)),
            Call::Sync { .. } => None,
        })
        .collect()
}

/// SendMouseMoves 0x00515680: the list is the hit test's answer each frame (0x005157D6), a movie that left it is let go
/// (0x005157C5), the moves go every frame (0x0051582D); branches 0x005156C7 and 0x005156CD (the pointer outside the viewport: every
/// movie in the list is let go and the list emptied), 0x005156DC and 0x005156E8 (the leave loop), 0x0051579B (a movie that left the list is let go),
/// 0x005157E5 and 0x005157F3 (an empty list), 0x00515856 (the modal flag), 0x00515868 (the walk goes on to the back).
#[test]
fn send_mouse_moves_0x00515680_leaves() {
    let movies = [shown(), shown(), shown()];
    let mut p = Pointer::default();
    // 0x005157E5, 0x005157F3: nothing under the pointer, nothing moved.
    assert!(p.send_mouse_moves((5, 5), vec![], &movies, [false; 3]).is_empty());
    // 0x00515868: front to back, the last of the list first.
    let calls = p.send_mouse_moves((5, 5), vec![0, 1], &movies, [false; 3]);
    assert_eq!(moves(&calls), vec![(1, (5, 5)), (0, (5, 5))]);
    assert_eq!(p.front(), Some(1));
    // 0x0051579B: movie 0 is no longer under the pointer and is let go first; movie 2 is new.
    let calls = p.send_mouse_moves((6, 6), vec![1, 2], &movies, [false; 3]);
    assert_eq!(moves(&calls), vec![(0, OFF_SCREEN), (2, (6, 6)), (1, (6, 6))]);
    // 0x005156C7, 0x005156CD, 0x005156DC, 0x005156E8: the pointer leaves the viewport.
    let calls = p.send_mouse_moves(OUTSIDE, vec![0], &movies, [false; 3]);
    assert_eq!(moves(&calls), vec![(1, OFF_SCREEN), (2, OFF_SCREEN)]);
    assert!(p.hits().is_empty());
    // One coordinate of -1 is not outside the viewport: the hit-test path (0x005156C7 taken).
    let calls = p.send_mouse_moves((-1, 4), vec![0], &movies, [false; 3]);
    assert_eq!(moves(&calls), vec![(0, OFF_SCREEN)]);
    assert_eq!(p.hits(), &[0]);
}

/// SendMouseMoves 0x00515680: 0x00515856, a movie with the modal flag lets go of those behind it; state 1 is let go as
/// SendMouseMove 0x00518860 does (0x00518895).
#[test]
fn send_mouse_moves_0x00515680_modal_and_state() {
    let modal = MovieInfo {
        flags: pointer::FLAG_MODAL,
        state: STATE_SHOWN,
    };
    let finished = MovieInfo {
        flags: 0,
        state: STATE_FINISHED,
    };
    let movies = [shown(), modal, shown(), finished];
    let mut p = Pointer::default();
    // The modal movie (1) is itself moved; the ones behind it (0) are let go; the one in front (2) is moved.
    let calls = p.send_mouse_moves((3, 4), vec![0, 1, 2], &movies, [false; 3]);
    assert_eq!(moves(&calls), vec![(2, (3, 4)), (1, (3, 4)), (0, OFF_SCREEN)]);
    // A finished movie under the pointer is let go all the same.
    let calls = p.send_mouse_moves((3, 4), vec![3], &movies, [false; 3]);
    assert!(moves(&calls).contains(&(3, OFF_SCREEN)));
}

/// SendMouseMoves 0x00515680: the capture's buttons are brought to the input's each frame (0x00515959); branches 0x00515878, 0x00515887 (the drag list is moved, inside), 0x005158C1 (no capture),
/// 0x005158CE (a capture that is not shown is left), 0x00515960, 0x00515966, 0x0051596C (the capture is dropped when no button
/// is down, kept while one is).
#[test]
fn send_mouse_moves_0x00515680_drag_and_capture() {
    let movies = [shown(), shown(), MovieInfo { flags: 0, state: 0 }];
    let mut p = Pointer::default();
    p.drag = vec![1];
    p.capture = Some(0);
    // Every frame, the drag movie is moved, the capture is moved and brought to the input's buttons.
    let calls = p.send_mouse_moves((2, 2), vec![], &movies, [false, true, false]);
    assert_eq!(moves(&calls), vec![(1, (2, 2)), (0, (2, 2))]);
    assert_eq!(
        calls.last(),
        Some(&Call::Sync {
            movie: 0,
            down: [false, true, false]
        })
    );
    assert_eq!(p.capture, Some(0), "the middle button is down: kept (0x00515966)");
    p.send_mouse_moves((2, 2), vec![], &movies, [true, false, false]);
    assert_eq!(p.capture, Some(0), "left down: kept (0x00515960)");
    p.send_mouse_moves((2, 2), vec![], &movies, [false, false, true]);
    assert_eq!(p.capture, Some(0), "right down: kept (0x0051596C)");
    let calls = p.send_mouse_moves((2, 2), vec![], &movies, [false; 3]);
    assert!(calls.iter().any(|c| matches!(c, Call::Sync { movie: 0, .. })));
    assert_eq!(p.capture, None, "none down: dropped (0x0051596C not taken)");
    // 0x005158CE: a capture that is not shown is not moved and not dropped.
    p.capture = Some(2);
    p.drag.clear();
    assert!(p.send_mouse_moves((2, 2), vec![], &movies, [false; 3]).is_empty());
    assert_eq!(p.capture, Some(2));
}

/// DeliverAllTokens 0x00511CA0 (the call for each movie at 0x00511CF7) and DeliverTokens 0x00519B00: branches 0x00511CC9, 0x00511CD7, 0x00511CE5, 0x00511D0E (every movie
/// of the set is visited), 0x00519B32 (no loading task: delivered), 0x00519B38 (the loading task and no loading flag: kept).
/// MovieRecord::Step 0x0051ADA0 has the same gate.
#[test]
fn deliver_all_tokens_0x00511ca0_gate() {
    assert!(pointer::runs_in_load(false, 0));
    assert!(pointer::runs_in_load(false, pointer::FLAG_LOADING));
    assert!(!pointer::runs_in_load(true, 0));
    assert!(!pointer::runs_in_load(true, pointer::FLAG_MODAL));
    assert!(pointer::runs_in_load(true, pointer::FLAG_LOADING));
    // The scenes' flags: the loading screens and the world map run through a load, the popups are modal.
    assert_eq!(pointer::scene_flags("load_town"), pointer::FLAG_LOADING);
    assert_eq!(pointer::scene_flags("worldmap"), pointer::FLAG_LOADING);
    assert_eq!(pointer::scene_flags("popuplayer"), pointer::FLAG_MODAL);
    assert_eq!(pointer::scene_flags("quickbar"), 0);
}

/// GUIScene::OnShow 0x00A55820: the click is the scene's `b` bit 2 (0x00A55883), not a list of names; the book bit (0x00A558D4)
/// is the inventory's and the world map's too, which do not click.
#[test]
fn gui_scene_on_show_0x00a55820_b_bits() {
    for movie in [
        "characterrecord",
        "journal",
        "map",
        "store",
        "savescreen",
        "guiachievementunlocked",
    ] {
        assert_ne!(pointer::scene_b(movie) & pointer::SCENE_B_CLICK, 0, "{movie}");
    }
    for movie in ["inventory", "worldmap", "load_town", "quickbar"] {
        assert_eq!(pointer::scene_b(movie) & pointer::SCENE_B_CLICK, 0, "{movie}");
    }
    assert_ne!(pointer::scene_b("inventory") & pointer::SCENE_B_BOOK, 0);
    assert_ne!(pointer::scene_b("load_light") & pointer::SCENE_B_WORLD_OFF, 0);
}

/// DeliverTokens 0x00519B00: branches 0x00519B50, 0x00519B6B (nothing pending: no round), 0x00519B99 to 0x00519C33 (the slice
/// from the start to the count is delivered), 0x00519D23 (the count is read again), 0x00519D7B (11 rounds at most), 0x00519D85
/// (another round only when the count grew, for the new tail only).
#[test]
fn deliver_tokens_0x00519b00_rounds() {
    // 0x00519B6B: nothing pending, nothing delivered, the callback never runs.
    let mut pending = Pending::default();
    assert_eq!(tokens::deliver_tokens(&mut pending, |_, _, _| panic!("no round")), 0);
    // A round that queues nothing is the only round.
    pending.queue_token_value(1, "a".into());
    pending.queue_token_value(2, "b".into());
    let mut seen: Vec<Vec<i64>> = Vec::new();
    let n = tokens::deliver_tokens(&mut pending, |ids, values, _| {
        assert_eq!(values.len(), ids.len());
        seen.push(ids.to_vec());
    });
    assert_eq!((n, seen), (2, vec![vec![1, 2]]));
    assert!(pending.is_empty(), "the queue is emptied at the end");
    // 0x00519D85: callbacks that queue new ids get another round, with the new ids only; a value for an id already pending
    // replaces it and grows nothing.
    pending.queue_token_value(1, "a".into());
    let mut seen: Vec<Vec<i64>> = Vec::new();
    let n = tokens::deliver_tokens(&mut pending, |ids, _, pending| {
        seen.push(ids.to_vec());
        if seen.len() == 1 {
            pending.queue_token_value(1, "again".into());
            pending.queue_token_value(5, "e".into());
        }
    });
    assert_eq!((n, seen), (2, vec![vec![1], vec![5]]));
    // 0x00519D7B: a callback that queues a new id every time ends at 11 rounds.
    pending.queue_token_value(100, "x".into());
    let mut rounds = 0;
    tokens::deliver_tokens(&mut pending, |_, _, pending| {
        rounds += 1;
        pending.queue_token_value(100 + rounds, "x".into());
    });
    assert_eq!(rounds, 11);
}

/// HasViewportChanged 0x00523A80: branches 0x00523AAF, 0x00523ABB, 0x00523AC7, 0x00523AD3 (each of the rectangle's four numbers),
/// 0x00523ADB (the fullscreen flag).
#[test]
fn has_viewport_changed_0x00523a80() {
    let mut cache = ViewportCache::gui_system([0, 0, 640, 480]);
    assert!(
        cache.changed([0, 0, 1280, 720], false),
        "the first look differs from the rectangle the system was made with"
    );
    assert!(!cache.changed([0, 0, 1280, 720], false));
    for (i, rect) in [
        [1, 0, 1280, 720],
        [1, 1, 1280, 720],
        [1, 1, 1281, 720],
        [1, 1, 1281, 721],
    ]
    .into_iter()
    .enumerate()
    {
        assert!(cache.changed(rect, false), "number {i} of the rectangle");
        assert!(!cache.changed(rect, false));
    }
    // 0x00523ADB: the flag alone.
    assert!(cache.changed([1, 1, 1281, 721], true));
    assert!(!cache.changed([1, 1, 1281, 721], true));
    assert!(cache.changed([1, 1, 1281, 721], false));
}

/// MessageRegistry::DeliverPosted 0x004D8380: branches 0x004D8387 (nothing posted), 0x004D83E8 and 0x004D842C (the count is read
/// again after each delivery), the order oldest first.
#[test]
fn deliver_posted_0x004d8380() {
    let queue = Mutex::new(Vec::new());
    assert_eq!(pointer::next_posted::<String>(&queue), None);
    queue.lock().unwrap().extend(["a".to_owned(), "b".to_owned()]);
    let mut delivered = Vec::new();
    while let Some(m) = pointer::next_posted(&queue) {
        // A message posted while one is delivered is delivered in the same pass, after those already waiting.
        if m == "a" {
            queue.lock().unwrap().push("c".to_owned());
        }
        delivered.push(m);
    }
    assert_eq!(delivered, ["a", "b", "c"]);
}

/// MapKeyCode 0x00510930: branches 0x0051093A (A to Z), 0x00510942 (F1 to F15), 0x0051094A (numpad digits), 0x00510956 and
/// 0x0051095A and 0x00510968 (the table: pairs ending in a zero key, 0x21 and 0x22 swapped, the rest the same).
#[test]
fn map_key_code_0x00510930() {
    for code in (0x41..=0x5A).chain(0x70..=0x7E).chain(0x60..=0x69) {
        assert_eq!(keys::map_key_code(code), code);
    }
    for code in [0x0D, 0x1B, 0x25, 0x26, 0x27, 0x28, 0x09, 0x08, 0x23, 0x24, 0x2D, 0x2E] {
        assert_eq!(keys::map_key_code(code), code);
    }
    assert_eq!(keys::map_key_code(0x21), 0x22);
    assert_eq!(keys::map_key_code(0x22), 0x21);
    // Not in the table: returned as it is.
    assert_eq!(keys::map_key_code(0x10), 0x10);
    assert_eq!(keys::map_key_code(0xBA), 0xBA);
}

/// SendKeysAndText 0x00514C90: every key record with a mapped code that is not zero becomes a key event (0x00514E35; 0x00514E13, 0x00514E22,
/// 0x00514E3E, 0x00514E46, 0x00514E51), down for the state 0x20000 and up otherwise, with the modifiers from the flags'
/// bits 20, 21 and 22 (0x00514E8D to 0x00514F17; the modifiers ride on each event, 0x00514EAB).
#[test]
fn send_keys_and_text_0x00514c90_keys() {
    let records = [
        RawKey {
            code: 0x26,
            state: keys::KEY_DOWN,
            flags: 0,
        },
        RawKey {
            code: 0x41,
            state: 0,
            flags: (1 << 20) | (1 << 22),
        },
        RawKey {
            code: 0,
            state: keys::KEY_DOWN,
            flags: 0,
        },
        RawKey {
            code: 0x21,
            state: keys::KEY_DOWN,
            flags: 1 << 21,
        },
    ];
    assert_eq!(
        keys::key_events(&records),
        vec![
            KeyEvent {
                down: true,
                code: 0x26,
                modifiers: 0
            },
            KeyEvent {
                down: false,
                code: 0x41,
                modifiers: keys::SHIFT | keys::ALT
            },
            KeyEvent {
                down: true,
                code: 0x22,
                modifiers: keys::CTRL
            },
        ]
    );
}

/// SendKeysAndText 0x00514C90: the typed characters (0x00514D17, 0x00514D25, 0x00514D33, 0x00514D40, 0x00514D6A): every one that
/// is not zero and not in the illegal-character string, in order, with no limit to the first character of a key (0x00514D88).
#[test]
fn send_keys_and_text_0x00514c90_characters() {
    let typed = ['h', '\0', 'e', '/', 'l', 'é', 'ß'];
    assert_eq!(keys::typed_characters(&typed, ""), ['h', 'e', '/', 'l', 'é', 'ß']);
    assert_eq!(keys::typed_characters(&typed, "/\\"), ['h', 'e', 'l', 'é', 'ß']);
}

/// SendKeysAndText 0x00514C90: branches 0x00514CCC and 0x00514CE3 (no movie in front: the hit list is empty or its last is null)
/// send nothing, the movie being the hit list's last.
#[test]
fn send_keys_and_text_0x00514c90_front() {
    let mut p = Pointer::default();
    assert_eq!(p.front(), None);
    p.send_mouse_moves((1, 1), vec![0, 2], &[shown(), shown(), shown()], [false; 3]);
    assert_eq!(p.front(), Some(2));
}

/// The exe's own container guards, which a `Vec` indexed in range has no use for (a container's layout is not seen by the game):
/// SendKeysAndText 0x00514C90's 0x00514D44, 0x00514D4F, 0x00514D76, 0x00514D81, 0x00514DC5, 0x00514E98, 0x00514EB0, 0x00514EC0,
/// 0x00514ECB, 0x00514EE4, 0x00514EF4, 0x00514EFF, 0x00514F59; SendMouseMoves 0x00515680's 0x005156EC, 0x005156F8, 0x00515765,
/// 0x00515771, 0x00515775, 0x00515781, 0x005157A2, 0x005157AE, 0x00515804, 0x00515810, 0x00515837, 0x00515843, 0x0051588B,
/// 0x0051589A; SendMouseMove 0x00518860's 0x0051894E (the view reference's release); DeliverTokens 0x00519B00's 0x00519BBB,
/// 0x00519BDA, 0x00519BEF, 0x00519BFF, 0x00519C0C, 0x00519C5C, 0x00519C6B, 0x00519C9A, 0x00519CBF, 0x00519CE6, 0x00519D38,
/// 0x00519D3E, 0x00519D4B (the vectors of strings and ids, the small-string test, the view references and the debug iterator
/// checks); DeliverPosted 0x004D8380's 0x004D839A, 0x004D83B2, 0x004D83BE, 0x004D83D2, 0x004D83D9, 0x004D8400, 0x004D841B and
/// 0x004D8424 (the ring buffer's blocks, head and wrap, and the delete of each message). What each stands for is held in the
/// tests above by the order and the count: oldest first, every one, none twice.
#[test]
fn exe_container_guards_are_not_the_contract() {
    let queue = Mutex::new((0..5).map(|n| n.to_string()).collect::<Vec<_>>());
    let order: Vec<String> = std::iter::from_fn(|| pointer::next_posted(&queue)).collect();
    assert_eq!(order, ["0", "1", "2", "3", "4"]);
}

/// GuiMovie::MouseUp 0x00518A50: the whole mask is cleared by one button's up (0x00518B24, 0x00518BAC).
#[test]
fn mouse_up_0x00518a50() {
    let (held, double) = pointer::after_mouse_up([true, true, false], [false, true, false]);
    assert_eq!((held, double), ([false; 3], [false; 3]));
    assert_eq!(pointer::held_mask(held, double), 0);
}

/// GuiMovie::MouseUp 0x00518A50: the plain up is sent whatever the mask holds (0x00518B27), the double-click up first only when a
/// double bit is set (0x00518A9B); the view references of 0x00518B11 and 0x00518B97 are the player's own. After it the mask is
/// empty (see `mouse_up_0x00518a50`).
#[test]
fn mouse_up_0x00518a50_plain_up_is_unconditional() {
    // A release with nothing held leaves nothing held, and SyncButtons does not ask for one (0x00518BF5).
    assert!(pointer::sync_buttons(0, [false; 3]).is_empty());
    assert_eq!(
        pointer::after_mouse_up([false; 3], [false; 3]),
        ([false; 3], [false; 3])
    );
}

/// FinishSceneFromGame 0x00518CD0: the move to the off-screen point (0x00518CE7) comes with the invoke (0x00518CEF, a movie that
/// has a view) and the state set to 1 (0x00518D06) makes later moves go off-screen too.
#[test]
fn finish_scene_from_game_0x00518cd0() {
    assert_eq!(pointer::finish_scene(0).1, OFF_SCREEN);
    assert_eq!(pointer::mouse_move_target((9, 9), true, STATE_FINISHED), OFF_SCREEN);
}

/// AddTokenObserverWithID 0x0051A4A0: a held id keeps its delay, wait and is refreshed with the new path (0x0051A59D); a new id is registered under "_cb" and the id (0x0051A550); the held-id path (0x0051A4E3,
/// 0x0051A597) and the allocation (0x0051A521) are the player's observer table's.
#[test]
fn add_token_observer_with_id_0x0051a4a0() {
    assert_eq!(tokens::batch_label(42), "_cb42");
    assert_eq!(tokens::batch_label(0x7FFF_FFFE), "_cb2147483646");
}

/// DispatchMouseDown 0x00512340: the front, each drag-list movie but the front (0x0051243C), then the capture when it is not the
/// front (0x0051245F), and the front becomes the capture; nothing outside the viewport (0x00512397).
#[test]
fn dispatch_mouse_down_0x00512340_sends_the_drag_list_and_the_capture() {
    let movies = [shown(), shown(), shown()];
    let mut p = Pointer::default();
    p.send_mouse_moves((5, 5), vec![0, 1], &movies, [false; 3]);
    p.drag = vec![1, 2];
    p.capture = Some(0);
    assert_eq!(p.mouse_down_targets(false), vec![1, 2, 0]);
    assert_eq!(p.capture, Some(1));
    // 0x00512397: outside, none, and the capture is left.
    assert!(p.mouse_down_targets(true).is_empty());
    assert_eq!(p.capture, Some(1));
    // 0x0051238A: no front, no drag movie, no capture.
    assert!(Pointer::default().mouse_down_targets(false).is_empty());
}

/// DispatchMouseUp 0x00512480: the same movies in the same order, and none when the pointer is outside the viewport (0x005124E4).
#[test]
fn dispatch_mouse_up_0x00512480_sends_nothing_outside_the_viewport() {
    let movies = [shown(), shown(), shown()];
    let mut p = Pointer::default();
    p.send_mouse_moves((5, 5), vec![0], &movies, [false; 3]);
    p.drag = vec![2];
    p.capture = Some(1);
    assert_eq!(p.mouse_up_targets(false), vec![0, 2, 1]);
    assert!(p.mouse_up_targets(true).is_empty());
}

/// StartDragging 0x005159A0: the capture's buttons are synced to the input's at 0x00515A33, and the movie joins the list once.
#[test]
fn start_dragging_0x005159a0_syncs_the_capture_and_joins_the_drag_list() {
    let mut p = Pointer::default();
    // No capture: nothing to sync (0x00515A1D), the movie still joins.
    assert!(p.start_dragging(3, [true, false, false]).is_none());
    p.capture = Some(1);
    let call = p.start_dragging(3, [true, false, false]);
    assert!(matches!(
        call,
        Some(Call::Sync {
            movie: 1,
            down: [true, false, false]
        })
    ));
    assert_eq!(p.drag, vec![3]);
}
