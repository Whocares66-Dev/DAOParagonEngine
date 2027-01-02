use super::super::BookBack;

/// GUIBookback::Close 0x00717090 closes the back and clears ShowContents even on a second close.
#[test]
fn close_clears_only_the_back_and_contents() {
    for show_contents in [false, true] {
        for (show_black, front_up) in [(false, false), (true, true), (true, false), (false, true)] {
            let mut book = BookBack {
                show_contents,
                show_black,
                disable_triggers: false,
                front_up,
                back_up: true,
            };
            for _ in 0..2 {
                book.close();
                assert!(!book.back_up);
                assert!(!book.show_contents);
                assert_eq!((book.show_black, book.front_up), (show_black, front_up));
            }
        }
    }
}

/// The constructor (0x007178B0) leaves both attributes clear and both scenes down.
/// Opening the book shows both scenes. Hiding it (0x0060B1A0) clears ShowContents alone.
/// The movies send separate front and back close messages (0x00717100, 0x00717120).
#[test]
fn the_book_scenes_stay_up_until_the_movies_finish() {
    let mut book = BookBack::default();
    assert!(!book.show_contents && !book.show_black);
    assert!(!book.front_up && !book.back_up);
    book.book_shown();
    assert!(book.back_up && book.front_up);
    book.show_contents = true;
    book.show_black = true;
    book.hide_book_back(true);
    assert!(book.back_up && book.show_contents);
    for _ in 0..2 {
        book.book_hidden();
        assert!(book.back_up && book.front_up && book.show_black);
        assert!(!book.show_contents);
    }
    book.hide_book_front();
    assert!(!book.front_up && book.back_up);
    book.hide_book_back(false);
    assert!(!book.back_up);
}

/// ShowBookFrontMessage 0x007170C0 skips the show during travel to the destination (state 2).
#[test]
fn show_book_front_only_affects_the_front_and_skips_travel() {
    for (travel, shows) in [
        (None, true),
        (Some(0), true),
        (Some(1), true),
        (Some(2), false),
        (Some(3), true),
        (Some(255), true),
    ] {
        for front_up in [false, true] {
            for (show_contents, show_black, back_up) in [
                (false, false, false),
                (true, true, true),
                (true, false, true),
                (false, true, false),
            ] {
                let before = BookBack {
                    show_contents,
                    show_black,
                    disable_triggers: false,
                    front_up,
                    back_up,
                };
                let mut book = before;
                book.show_book_front(travel);
                assert_eq!(
                    book,
                    BookBack {
                        front_up: shows || front_up,
                        ..before
                    },
                    "{travel:?}"
                );
            }
        }
    }
}

/// HideBookFrontMessage 0x00717100 hides just scene 0x3C.
#[test]
fn hide_book_front_leaves_the_back_and_its_attributes() {
    for front_up in [false, true] {
        for (back_up, show_contents, show_black) in [(true, true, true), (false, false, false), (true, false, true)] {
            let before = BookBack {
                show_contents,
                show_black,
                disable_triggers: false,
                front_up,
                back_up,
            };
            let mut book = before;
            book.hide_book_front();
            assert_eq!(
                book,
                BookBack {
                    front_up: false,
                    ..before
                }
            );
        }
    }
}

/// HideBookBackMessage 0x00717120 skips a held book. CloseScene 0x00606650 calls Close
/// only on a shown scene, so an already hidden back keeps its contents.
#[test]
fn hide_book_back_closes_only_a_shown_unheld_back() {
    for (held, back_up, closes) in [
        (true, true, false),
        (true, false, false),
        (false, false, false),
        (false, true, true),
    ] {
        for (show_contents, show_black, front_up) in [
            (false, false, false),
            (true, true, true),
            (false, true, false),
            (false, true, true),
            (true, false, true),
            (true, false, false),
        ] {
            let before = BookBack {
                show_contents,
                show_black,
                disable_triggers: false,
                front_up,
                back_up,
            };
            let mut book = before;
            book.hide_book_back(held);
            let expected = if closes {
                BookBack {
                    back_up: false,
                    show_contents: false,
                    ..before
                }
            } else {
                before
            };
            assert_eq!(book, expected, "held={held}, before={before:?}");
        }
    }
}
