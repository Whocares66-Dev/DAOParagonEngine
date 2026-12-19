//! Contracts the movie host relies on when forwarding input and delivering tokens.

use paragon_core::gui::pointer::{self, ButtonCall, OUTSIDE, Viewport, ViewportCache};
use paragon_core::gui::scenes::gui_scene_on_show;
use paragon_core::gui::tokens::{self, Pending};
use paragon_gui::keys::{self, KeyEvent, RawKey};
use std::sync::Mutex;

const VIEW: Viewport = Viewport {
    enabled: true,
    left: 100,
    top: 10,
    width: 800,
    height: 600,
};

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
    // 0x0051089F compares y with left + width. Make that limit tighter than top + height.
    let tall = Viewport { height: 1000, ..VIEW };
    assert_eq!(pointer::mouse_to_viewport((150, 900), Some(tall)), (50, 890));
    assert_eq!(pointer::mouse_to_viewport((150, 901), Some(tall)), OUTSIDE);
    // 0x005108A6: above the top.
    assert_eq!(pointer::mouse_to_viewport((150, 9), Some(VIEW)), OUTSIDE);
    // 0x005108B1: y against top + height (610); the rectangle's width test above it (900) is the looser one here.
    assert_eq!(pointer::mouse_to_viewport((150, 610), Some(VIEW)), (50, 600));
    assert_eq!(pointer::mouse_to_viewport((150, 611), Some(VIEW)), OUTSIDE);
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
    assert_eq!(pointer::sync_buttons(0x10, [false; 3]), vec![Up(0)]);
    // MouseUp (0x00518A50) clears both held and double-click bits. The next
    // sync must press both buttons again if the input still reports them down.
    let (held, double) = pointer::after_mouse_up([true, true, false], [false, true, false]);
    assert_eq!((held, double), ([false; 3], [false; 3]));
    let mask = pointer::held_mask(held, double);
    assert_eq!(mask, 0);
    assert!(pointer::sync_buttons(mask, [false; 3]).is_empty());
    assert_eq!(pointer::sync_buttons(mask, [true, false, true]), [Down(0), Down(1)]);
}

/// SyncButtons (0x00518BD0) reads the mask again before testing middle and right.
/// MouseUp (0x00518A50) clears every bit with logical negation, even on a double click.
#[test]
fn sync_buttons_0x00518bd0_stops_releasing_after_the_first_mouse_up() {
    assert_eq!(
        pointer::sync_buttons(0x11 | 0x44 | 0x22, [false; 3]),
        [ButtonCall::Up(0)]
    );
}

/// DeliverTokens (0x00519B00) and Step (0x0051ADA0) gate delivery by movie flag 0x10.
/// Exercise the scene lookup that drive_movies uses during a load.
#[test]
fn deliver_all_tokens_0x00511ca0_gate() {
    for (movie, flags, during_load) in [
        ("load_town", 0x10, true),
        ("worldmap", 0x10, true),
        ("popuplayer", 0x20, false),
        ("quickbar", 0, false),
    ] {
        let actual = pointer::scene_flags(movie);
        assert_eq!(actual, flags, "{movie}");
        assert!(pointer::runs_in_load(false, actual), "{movie}");
        assert_eq!(pointer::runs_in_load(true, actual), during_load, "{movie}");
    }
}

/// GUIScene::OnShow (0x00A55820) tests the click, book and world bits independently.
/// The host resolves each movie's behaviour from the scenes registered at 0x00613B40.
#[test]
fn gui_scene_on_show_0x00a55820_b_bits() {
    for (movie, click, book, world_off) in [
        ("characterrecord", true, true, false),
        ("journal", true, true, false),
        ("map", true, true, false),
        ("store", true, true, false),
        ("savescreen", true, false, false),
        ("guiachievementunlocked", true, false, false),
        ("inventory", false, true, false),
        ("worldmap", false, true, false),
        ("load_town", false, false, true),
        ("load_light", false, false, true),
        ("quickbar", false, false, false),
    ] {
        let show = gui_scene_on_show(pointer::scene_b(movie));
        assert_eq!(
            (show.click, show.book_back_up, show.world_off),
            (click, book, world_off),
            "{movie}"
        );
    }
}

/// DeliverTokens (0x00519B00) rereads the queue size after each callback.
/// Overwriting a pending value and adding another id must deliver only the new tail.
#[test]
fn deliver_tokens_0x00519b00_rounds() {
    let mut pending = Pending::default();
    pending.queue_token_value(1, "a".into());
    pending.queue_token_value(2, "b".into());
    let mut rounds = Vec::new();
    let n = tokens::deliver_tokens(&mut pending, |ids, values, pending| {
        rounds.push((ids.to_vec(), values.to_vec()));
        if rounds.len() == 1 {
            pending.queue_token_value(1, "again".into());
            pending.queue_token_value(5, "e".into());
        }
    });
    assert_eq!(n, 3);
    assert_eq!(
        rounds,
        [
            (vec![1, 2], vec!["a".to_owned(), "b".to_owned()]),
            (vec![5], vec!["e".to_owned()])
        ]
    );
    assert!(pending.is_empty());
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
            state: 0x20000,
            flags: 0,
        },
        RawKey {
            code: 0x41,
            state: 0,
            flags: (1 << 20) | (1 << 22),
        },
        RawKey {
            code: 0,
            state: 0x20000,
            flags: 0,
        },
        RawKey {
            code: 0x21,
            state: 0x20000,
            flags: 1 << 21,
        },
        RawKey {
            code: 0x42,
            state: 0x20001,
            flags: 1 << 20,
        },
        RawKey {
            code: 0x43,
            state: 0x20000,
            flags: 1 << 22,
        },
    ];
    assert_eq!(
        keys::key_events(&records).collect::<Vec<_>>(),
        vec![
            KeyEvent {
                down: true,
                code: 0x26,
                modifiers: 0
            },
            KeyEvent {
                down: false,
                code: 0x41,
                modifiers: 0x05
            },
            KeyEvent {
                down: true,
                code: 0x22,
                modifiers: 0x02
            },
            KeyEvent {
                down: false,
                code: 0x42,
                modifiers: 0x01
            },
            KeyEvent {
                down: true,
                code: 0x43,
                modifiers: 0x04
            },
        ]
    );
}

/// SendKeysAndText 0x00514C90: the typed characters (0x00514D17, 0x00514D25, 0x00514D33, 0x00514D40, 0x00514D6A): every one that
/// is not zero and not in the illegal-character string, in order, with no limit to the first character of a key (0x00514D88).
#[test]
fn send_keys_and_text_0x00514c90_characters() {
    let typed = ['h', '\0', 'e', '/', 'l', 'é', 'ß'];
    assert_eq!(
        keys::typed_characters(&typed, "").collect::<Vec<_>>(),
        ['h', 'e', '/', 'l', 'é', 'ß']
    );
    assert_eq!(
        keys::typed_characters(&typed, "/\\").collect::<Vec<_>>(),
        ['h', 'e', 'l', 'é', 'ß']
    );
}
