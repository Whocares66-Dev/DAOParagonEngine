use super::pregame::PREGAME_THEME;
use super::*;
use crate::gui::Interface;
use crate::gui::full_screen::Screen;
use crate::gui::tree::{Hud, IN_GAME, Tree};
use crate::gui::{GameMode, scenes};

/// The HUD's seven movies, in `ShowHud`'s order.
const HUD_MOVIES: [&str; 7] = [
    "floatylayer",
    "navbar",
    "armycontrol",
    "minimap",
    "portraits",
    "quickbar",
    "notifications",
];
use crate::gui::mode_effects::{BASE_CREDITS_ENTRY, credits_file_name};
use crate::gui::tree::{BookBack, ItemView, StoreView};
use crate::world::World;

/// A tree with a book screen (the skills) up in game: `book_up` holds.
/// The book's frame: the shows and closes the stack made since the last, taken as the host's scene hooks take them.
fn book_frame(t: &mut Tree) {
    let changes = t.full_screens.take_changes();
    t.book_scene(&changes);
}

fn book_tree() -> Tree {
    let mut t = Tree {
        front_end: 2,
        ..Tree::default()
    };
    t.full_screens.show_only(Screen::Skills);
    assert!(t.book_up());
    t
}

/// A book scene's close (the book bit, 8, tested at 0x00A5595E) calls `SetShowBookBack(false)` (GUI system slot
/// 0x64 with 0, 0x00A55987): `GUI.ShowBookBack` reads 0 and the book's contents are hidden (0x0060B1D1).
#[test]
fn gui_scene_close_0x00a55910_of_a_book_scene_clears_show_book_back() {
    let mut t = book_tree();
    book_frame(&mut t);
    t.book_message("ShowBookContents", 0);
    assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("1"));
    assert!(t.bookback.show_contents);
    t.pop_full_screens();
    book_frame(&mut t);
    assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("0"));
    assert!(!t.bookback.show_contents);
}

/// `GameModePregame::Enter` (0x0064CB50) pushes the data's scene when it is not -1 (`CMP -1` at 0x0064CCCF,
/// `ShowAndPushScene` at 0x0064CCD7): `ReturnToStartMenu(TRUE)`'s scene, the credits', is up over the start menu
/// with the base game's credits file.
#[test]
fn game_mode_pregame_enter_0x0064cb50_pushes_the_credits_the_data_holds() {
    let mut w = World::default();
    w.return_to_start_menu(true);
    // The controller's take hands the request's data to the mode (`AcceptData` 0x0064CA30).
    w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    assert_eq!(w.interface().pregame.scene, Screen::Credits.id());
    let mut t = Tree {
        pregame_scene: Screen::of_id(w.interface().pregame.scene),
        ..Tree::default()
    };
    t.game_mode_pregame_enter("en-us", |_| false);
    assert_eq!(t.full_screens.ids(), [Screen::Credits]);
    assert!(t.up(Screen::Credits));
    assert_eq!(t.credits_name, "dao_en-us.cre");
    assert_eq!(t.credits_name, credits_file_name(BASE_CREDITS_ENTRY, "en-us"));
}

/// `ReturnToStartMenu(TRUE)` (0x005DD310) with a module whose credits are a resource: the credits scene the pregame
/// mode pushes shows the module's file (0x005DD49C, written to the scene at 0x005DD4CF), not `dao`'s.
#[test]
fn return_to_start_menu_0x005dd310_shows_the_modules_credits_where_it_has_them() {
    let mut w = World::default();
    w.module_lists_mut().module_name = "Awakening".into();
    w.return_to_start_menu(true);
    // The controller's take hands the request's data to the mode (`AcceptData` 0x0064CA30).
    w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    let mut t = Tree {
        pregame_scene: Screen::of_id(w.interface().pregame.scene),
        pregame_credits_module: w.interface().pregame.credits_module.clone(),
        ..Tree::default()
    };
    t.game_mode_pregame_enter("en-us", |f| f == "awakening_en-us.cre");
    assert_eq!(t.full_screens.ids(), [Screen::Credits]);
    assert_eq!(t.credits_name, "awakening_en-us.cre");
}

/// `ReturnToStartMenu(TRUE)` (0x005DD310) with a module whose credits file is no resource (`JZ` at 0x005DD491): the
/// base game's `dao` file is shown.
#[test]
fn return_to_start_menu_0x005dd310_shows_dao_where_the_module_has_no_credits() {
    let mut w = World::default();
    w.module_lists_mut().module_name = "Single Player".into();
    w.return_to_start_menu(true);
    // The controller's take hands the request's data to the mode (`AcceptData` 0x0064CA30).
    w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    let mut t = Tree {
        pregame_scene: Screen::of_id(w.interface().pregame.scene),
        pregame_credits_module: w.interface().pregame.credits_module.clone(),
        ..Tree::default()
    };
    t.game_mode_pregame_enter("en-us", |f| f == "dao_en-us.cre");
    assert_eq!(t.credits_name, credits_file_name(BASE_CREDITS_ENTRY, "en-us"));
}

/// `ReturnToStartMenu(FALSE)` (0x005DD310) names no credits file (`JZ` at 0x005DD3FD): the name a start menu's
/// ShowCredits gave the scene is kept, even with a module that has credits.
#[test]
fn return_to_start_menu_0x005dd310_without_credits_leaves_the_credits_name() {
    let mut w = World::default();
    w.module_lists_mut().module_name = "Awakening".into();
    w.return_to_start_menu(false);
    // The controller's take hands the request's data to the mode (`AcceptData` 0x0064CA30).
    w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    let mut t = Tree {
        pregame_scene: Screen::of_id(w.interface().pregame.scene),
        pregame_credits_module: w.interface().pregame.credits_module.clone(),
        credits_name: "earlier_en-us.cre".into(),
        ..Tree::default()
    };
    t.game_mode_pregame_enter("en-us", |_| true);
    assert!(t.full_screens.is_empty());
    assert_eq!(t.credits_name, "earlier_en-us.cre");
}

/// `GameModePregame::Enter` (0x0064CB50) with the data's scene -1 pushes nothing (`JZ` at 0x0064CCD2):
/// `ReturnToStartMenu(FALSE)`'s start menu is alone, and no credits file is named.
#[test]
fn game_mode_pregame_enter_0x0064cb50_pushes_nothing_for_minus_one() {
    let mut w = World::default();
    w.return_to_start_menu(false);
    // The controller's take hands the request's data to the mode (`AcceptData` 0x0064CA30).
    w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    assert_eq!(w.interface().pregame.scene, NO_PREGAME_SCENE);
    let mut t = Tree {
        pregame_scene: Screen::of_id(w.interface().pregame.scene),
        ..Tree::default()
    };
    t.game_mode_pregame_enter("en-us", |_| false);
    assert!(t.full_screens.is_empty());
    assert!(!t.up(Screen::Credits));
    assert!(t.credits_name.is_empty());
    // A tree no request was filed on pushes none either.
    let mut t = Tree::default();
    t.game_mode_pregame_enter("en-us", |_| false);
    assert!(t.full_screens.is_empty());
}

/// `GameModePregame::Enter` (0x0064CB50) pushes the scene of the data the enter took (+0x84, 0x0064CCC9): the menu
/// shown again with no new request pushes nothing, and a new request with credits pushes them again.
#[test]
fn game_mode_pregame_enter_0x0064cb50_pushes_the_data_scene_once() {
    let credits = Screen::Credits;
    let mut t = Tree {
        pregame_scene: credits,
        ..Tree::default()
    };
    t.game_mode_pregame_enter("en-us", |_| false);
    t.full_screens.pop_all(); // the credits closed
    t.game_mode_pregame_enter("en-us", |_| false);
    assert!(t.full_screens.is_empty(), "the data's scene was taken");
    t.pregame_scene = credits;
    t.game_mode_pregame_enter("en-us", |_| false);
    assert_eq!(t.full_screens.ids(), [Screen::Credits]);
}

/// `GameModePregame::Enter` (0x0064CB50) sets the theme `music/_menu` (the string at 0x00B06C0C, `SetTheme` at
/// 0x0064CC91) before it looks at the data's scene: with the credits or without.
#[test]
fn game_mode_pregame_enter_0x0064cb50_sets_the_menu_theme() {
    for scene in [NO_PREGAME_SCENE, Screen::Credits.id()] {
        let mut t = Tree {
            pregame_scene: Screen::of_id(scene),
            ..Tree::default()
        };
        assert_eq!(t.game_mode_pregame_enter("en-us", |_| false), "music/_menu");
    }
    assert_eq!(PREGAME_THEME, "music/_menu");
}

/// GUIBookback::OnShow (0x007169D0) raises a fresh back, clears ShowContents
/// and preserves ShowBlack.
#[test]
fn a_fresh_book_show_clears_only_the_contents() {
    for black in [false, true] {
        for contents in [false, true] {
            let mut t = book_tree();
            t.bookback.show_black = black;
            t.bookback.show_contents = contents;
            book_frame(&mut t);
            assert!(t.bookback.back_up);
            assert!(!t.bookback.show_contents);
            assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("0"));
            assert_eq!(t.bookback.show_black, black);
        }
    }
}

/// With the back scene already shown (+0xBC set, JNZ 0x007169DA) the show does nothing: contents the book's frame 2
/// asked for (`ShowBookContents` 0x00716A40) stay shown, and the scene stays up.
#[test]
fn on_show_0x007169d0_when_already_shown_does_nothing() {
    let mut t = book_tree();
    book_frame(&mut t);
    assert!(t.book_message("ShowBookContents", 0));
    assert!(t.bookback.show_contents);
    let before = t.bookback;
    book_frame(&mut t);
    assert_eq!(t.bookback, before);
    assert!(t.bookback.show_contents && t.bookback.back_up);
}

/// `HideBookBack` (0x00717120) with no book screen up runs `GUIBookback::Close` (0x00717090): the back goes down
/// and the movie reads ShowContents 0; with the book up the message closes nothing.
#[test]
fn close_0x00717090_from_the_hide_book_back_message() {
    let mut t = book_tree();
    book_frame(&mut t);
    t.book_message("ShowBookContents", 0);
    assert!(t.book_message("GUIBookback.HideBookBack", 0));
    assert!(t.bookback.back_up && t.bookback.show_contents, "the book up: held");
    t.front_end = 0;
    assert!(!t.book_up());
    t.bookback.show_contents = true;
    assert!(t.book_message("GUIBookback.HideBookBack", 0));
    assert!(!t.bookback.back_up);
    assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("0"));
}

/// `SetShowBookBack` (0x0060B1A0) sets the ShowBookBack attribute to `show` (slot +0x54 at 0x0060B1B8): the movie
/// reads 1 once the book comes up and 0 once it goes.
#[test]
fn set_show_book_back_0x0060b1a0_sets_the_attribute() {
    let mut t = book_tree();
    book_frame(&mut t);
    assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("1"));
    t.full_screens.pop_all();
    book_frame(&mut t);
    assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("0"));
    // Cleared, the outro's HideBookBack (0x00717120) now closes the back.
    assert!(t.bookback.back_up);
    t.book_message("HideBookBack", 0);
    assert!(!t.bookback.back_up);
}

/// `SetShowBookBack(false)` gives scene 0x3B `SetShowContents(false)` (0x0060B1D1): the contents go, while
/// ShowBlack and both book scenes stay as they were.
#[test]
fn set_show_book_back_0x0060b1a0_false_hides_only_the_contents() {
    let mut t = book_tree();
    book_frame(&mut t);
    t.book_message("ShowBookContents", 0);
    t.book_message("ShowBookFront", 0);
    t.bookback.show_black = true;
    t.full_screens.pop_all();
    book_frame(&mut t);
    assert_eq!(
        t.bookback,
        BookBack {
            show_contents: false,
            show_black: true,
            disable_triggers: false,
            front_up: true,
            back_up: true,
        }
    );
    assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("0"));
}

/// `SetShowBookBack(true)` jumps past SetShowContents (JNZ 0x0060B1BC), and the back's OnShow (0x007169D0) does
/// nothing on a back still shown: the book coming back up during its outro keeps the contents as they are.
#[test]
fn set_show_book_back_0x0060b1a0_true_leaves_the_contents() {
    let mut t = book_tree();
    book_frame(&mut t);
    t.full_screens.pop_all();
    book_frame(&mut t);
    assert!(t.bookback.back_up, "the outro has not hidden the back yet");
    t.book_message("ShowBookContents", 0);
    t.full_screens.show_only(Screen::Skills);
    book_frame(&mut t);
    assert!(t.bookback.show_contents);
    assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("1"));
}

/// A Tab from one book screen to another (`ShowOnlyFullScreen` 0x00611740: the first's close, then the other's show,
/// in one frame): the close's `SetShowBookBack(false)` (0x0060B1A0) hides the contents, the show's
/// `SetShowBookBack(true)` leaves them so (JNZ 0x0060B1BC) and the back, still shown, takes no `OnShow` (0x007169DA):
/// the contents wait for the book to ask again (`ShowBookContents` 0x00716A40), the back and the attribute up, the
/// attribute's observer told of its two sets (`Set` 0x007358C0).
#[test]
fn a_tab_between_book_screens_hides_the_contents_until_the_book_asks_again() {
    use crate::gui::tree::observer::TokenObserver;
    let mut t = book_tree();
    book_frame(&mut t);
    let mut back = TokenObserver::new("GUI.ShowBookBack", 0.0);
    t.file_lists();
    assert!(back.update(t.walk("GUI.ShowBookBack"), 0.1), "first look");
    t.book_message("ShowBookContents", 0);
    assert!(t.bookback.show_contents);
    t.full_screens.show_only(Screen::Inventory);
    assert!(Screen::Inventory.book());
    book_frame(&mut t);
    assert!(!t.bookback.show_contents, "hidden by the close");
    assert!(t.bookback.back_up);
    assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("1"));
    // The attribute set false and true again: its observer is told, the text "1" as it was.
    t.file_lists();
    assert!(back.update(t.walk("GUI.ShowBookBack"), 0.1), "told of the Tab");
    assert_eq!(back.told(), Some("1"));
    t.file_lists();
    assert!(!back.update(t.walk("GUI.ShowBookBack"), 0.1), "once");
    assert!(t.book_message("ShowBookContents", 0));
    assert!(t.bookback.show_contents);
}

/// The contents hidden by a show come back only on `ShowBookContents` (0x00716A40) after it: shown, the book's
/// frame 2 message sets ShowContents to 1.
#[test]
fn on_show_0x007169d0_then_show_book_contents_shows_them() {
    let mut t = book_tree();
    t.bookback.show_contents = true;
    book_frame(&mut t);
    assert!(!t.bookback.show_contents);
    t.book_message("ShowBookContents", 0);
    assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("1"));
}

/// `GameModeDialog::Leave` calls CloseSlideshow (0x00610890) and CloseConversation (0x00610870).
/// Both calls use CloseScene (slot +0x38).
#[test]
fn leaving_dialogue_closes_both_dialogue_movies() {
    assert!(!hidden_not_closed("slideshow"));
    assert!(!hidden_not_closed("conversation"));
    assert!(HUD_MOVIES.iter().all(|m| hidden_not_closed(m)));
}

/// `GuiFSCommand::SetValue` 0x0051BD40 sets the attribute the path names from the value's text (slot +0x28,
/// 0x0051BDED): the tree reads it back.
#[test]
fn set_value_0x0051bd40_sets_the_attribute_from_the_value() {
    let mut t = Tree::default();
    assert!(t.set_value("GUI.TestString Two Words"));
    assert_eq!(t.get("GUI.TestString").as_deref(), Some("Two Words"));
    assert!(t.set_value("GUIJournal.LastSelectedQuest q1"));
    assert_eq!(t.get("GUIJournal.LastSelectedQuest").as_deref(), Some("q1"));
}

/// With no space the path and the value are both the whole argument (npos + 1 wraps to 0, 0x0051BDA7).
#[test]
fn set_value_0x0051bd40_with_no_space_sets_the_whole_argument_on_itself() {
    let mut t = Tree::default();
    assert!(t.set_value("GUI.TestString"));
    assert_eq!(t.get("GUI.TestString").as_deref(), Some("GUI.TestString"));
}

/// A path naming no attribute (`Find` null or `g_nullAttribute`, 0x0051BDD6 to 0x0051BDDF; for `SetValueUnicode`
/// 0x0051F6E0 0x0051F857 and 0x0051F85B) takes nothing.
#[test]
fn set_value_0x0051bd40_a_missing_attribute_takes_nothing() {
    for unicode in [false, true] {
        let mut t = Tree::default();
        let before = t.journal_scene.clone();
        for missing in [
            "GUIJournal.NoSuch",
            "GUI.NoSuchAttribute",
            "NoSuchRoot.Field",
            "ClientOptions.GameOptions.NoSuchOption",
            "Journal.LastSelectedQuest",
            "WorldMap.NoSuchField",
        ] {
            let args = if unicode {
                format!("{missing} Ça")
            } else {
                format!("{missing} 1")
            };
            assert!(
                !if unicode {
                    t.set_value_unicode(&args)
                } else {
                    t.set_value(&args)
                },
                "{missing} unicode {unicode}"
            );
            assert_eq!(t.get(missing), None, "{missing} unicode {unicode}");
        }
        assert_eq!(t.journal_scene, before, "unicode {unicode}");
    }
}

/// `GuiFSCommand::SetValueUnicode` 0x0051F6E0 sets the attribute the path names (slot +0x28, 0x0051F872) from the
/// value decoded to 16-bit units (`DecodeString` 0x0090ED00 at 0x0051F811): the basic plane's characters reach the
/// attribute as they are, one beyond it as U+FFFD (0x0090ED27); with no space the attribute takes the whole
/// argument.
#[test]
fn set_value_unicode_0x0051f6e0_sets_the_attribute_from_the_decoded_value() {
    let mut t = Tree::default();
    assert!(t.set_value_unicode("SaveLoad.SaveName Ça ß Two"));
    assert_eq!(t.get("SaveLoad.SaveName").as_deref(), Some("Ça ß Two"));
    assert!(t.set_value_unicode("GUI.TooltipText a\u{1F600}b"));
    assert_eq!(t.get("GUI.TooltipText").as_deref(), Some("a\u{FFFD}b"));
    assert!(t.set_value_unicode("GUI.TestString"));
    assert_eq!(t.get("GUI.TestString").as_deref(), Some("GUI.TestString"));
}

/// 0x0051F6E0 sets what `SetValue` 0x0051BD40 sets where the value holds nothing to replace: the same slot +0x28
/// (0x0051F872, 0x0051BDED) of the same attribute.
#[test]
fn set_value_unicode_0x0051f6e0_sets_as_set_value_does() {
    let (mut a, mut b) = (Tree::default(), Tree::default());
    for args in ["GUI.TestString Two Words", "GUIJournal.LastSelectedQuest q1"] {
        assert_eq!(a.set_value_unicode(args), b.set_value(args));
    }
    assert_eq!(a.get("GUI.TestString").as_deref(), Some("Two Words"));
    assert_eq!(a.get("GUIJournal.LastSelectedQuest").as_deref(), Some("q1"));
    for path in ["GUI.TestString", "GUIJournal.LastSelectedQuest"] {
        assert_eq!(a.get(path), b.get(path));
    }
}

/// SetValue and 0x0051F6E0 (`SetValueUnicode`) touch only the attribute named: no other attribute changes.
#[test]
fn set_value_0x0051bd40_answers_nothing_and_touches_nothing_else() {
    for unicode in [false, true] {
        let mut t = Tree::default();
        assert!(t.set_attribute("GUI.TooltipText", "2"));
        assert!(if unicode {
            t.set_value_unicode("GUI.TestString é")
        } else {
            t.set_value("GUI.TestString 1")
        });
        assert_eq!(t.get("GUI.TooltipText").as_deref(), Some("2"), "unicode {unicode}");
        assert_eq!(
            t.get("GUI.TestString").as_deref(),
            Some(if unicode { "é" } else { "1" }),
            "unicode {unicode}"
        );
        assert!(!t.quit, "unicode {unicode}");
    }
}

/// `GUIStore::Close` (0x00729820) releases its list attributes (0x0072992F, 0x0072993A): once the store screen is
/// closed its StoreView lists nothing.
#[test]
fn gui_store_close_0x00729820_releases_the_store_list() {
    let mut t = Tree::default();
    t.full_screens.show_only(Screen::Store);
    t.store = Some(StoreView {
        id: 1,
        items: vec![ItemView::default()],
        ..Default::default()
    });
    assert_eq!(t.count("GUIStore.StoreView"), 1);
    t.pop_full_screens();
    assert_eq!(t.count("GUIStore.StoreView"), 0);
}

/// `RegisterHandler_StartDraggingMessage` 0x0060F9A0: `StartDraggingMessage` is registered to
/// `HandleMessage_StartDraggingMessage` 0x0060F3D0 (stored at 0x0060F9BF, registered at 0x0060FA25), so the message
/// is handled and the external drag begins: `GUI.Dragging` set (+0x194's slot 0x54 with 1, 0x0060F40F) and the host
/// asked to begin.
#[test]
fn register_handler_start_dragging_message_0x0060f9a0_routes_the_message_to_its_handler() {
    let mut tree = Tree::default();
    assert!(!tree.drag.active);
    assert!(tree.drag_message("GUI.StartDragging 1.5 2"));
    let drag = tree.drag.clone();
    assert!(drag.active, "GUI.Dragging set");
    assert!(drag.beginning, "the host asked to begin");
    assert!(!drag.ending);
}

/// StartDragging (0x0060F3D0) forwards the two message coordinates in order.
/// Missing arguments have the CreateDefault (0x00607EA0) zero values.
#[test]
fn start_dragging_handles_each_message_and_replaces_both_coordinates() {
    let mut tree = Tree::default();
    for (message, at) in [
        ("GUI.StartDragging 12.5 -3", (12.5, -3.0)),
        ("StartDragging 7 9.25", (7.0, 9.25)),
        ("GUI.StartDragging 5 6", (5.0, 6.0)),
        ("GUI.StartDragging", (0.0, 0.0)),
        ("GUI.StartDragging 8", (8.0, 0.0)),
        ("GUI.StartDragging 1 2", (1.0, 2.0)),
    ] {
        assert!(tree.drag_message(message), "{message}");
        assert_eq!(tree.drag.at, at, "{message}");
    }
    assert!(tree.drag_message("StartDragging x y"));
}

/// 0x0060F3D0 records the movie in front (the hit list's last, +0x80, into +0x234, 0x0060F41F-0x0060F440) and has
/// Tooltips told; with no movie in front it records none, and Tooltips is still told and the attribute still set.
#[test]
fn handle_message_start_dragging_message_records_the_front_movie() {
    let mut tree = Tree::default();
    tree.drag_message("GUI.StartDragging 1 2");
    tree.drag.settle(Some("inventory".into()));
    assert_eq!(tree.drag.from.as_deref(), Some("inventory"));
    assert!(tree.drag.tell_tooltips);
    assert!(!tree.drag.beginning);

    let mut none = Tree::default();
    none.drag_message("GUI.StartDragging 1 2");
    none.drag.settle(None);
    assert_eq!(none.drag.from, None);
    assert!(none.drag.tell_tooltips);
    assert!(none.drag.active);
}

/// The drag the handler begins is what the host joins Tooltips to the drag list for (0x005159A0): it lasts while
/// `GUI.Dragging` holds, and a StopDragging (0x0060F5E0) ends it.
#[test]
fn handle_message_start_dragging_message_keeps_the_drag_until_stopped() {
    let mut tree = Tree::default();
    tree.drag_message("GUI.StartDragging 1 2");
    tree.drag.settle(None);
    assert!(tree.drag.active);
    tree.drag_message("GUI.StopDragging 0");
    assert!(!tree.drag.active);
}

/// 0x0060F9A0 registers the handler for `StartDraggingMessage` alone: another message is not routed to it.
#[test]
fn register_handler_start_dragging_message_0x0060f9a0_routes_no_other_message() {
    let mut tree = Tree::default();
    assert!(!tree.drag_message("GUI.StartDraggingX 1 2"));
    assert!(!tree.drag_message("GUI.SetCursor hand2"));
    assert!(!tree.drag.active);
}

/// `RegisterHandler_StopDraggingMessage` 0x0060FA30: `StopDraggingMessage` is registered to
/// `HandleMessage_StopDraggingMessage` 0x0060F5E0 (stored at 0x0060FA4F, registered at 0x0060FAB5), so the message
/// is handled and the external drag ends: `GUI.Dragging` cleared and the host asked to end it.
#[test]
fn register_handler_stop_dragging_message_0x0060fa30_routes_the_message_to_its_handler() {
    let mut tree = Tree::default();
    tree.drag.active = true;
    assert!(tree.drag_message("GUI.StopDragging"));
    let drag = tree.drag.clone();
    assert!(!drag.active, "GUI.Dragging cleared");
    assert!(drag.ending, "the host asked to end");
    assert!(!drag.beginning);
}

/// 0x0060FA30 registers the handler for `StopDraggingMessage` alone: another message does not end a drag in
/// progress.
#[test]
fn register_handler_stop_dragging_message_0x0060fa30_routes_no_other_message() {
    let mut tree = Tree::default();
    tree.drag.active = true;
    assert!(!tree.drag_message("GUI.StopDraggingX"));
    assert!(!tree.drag_message("GUI.SetCursor hand2"));
    let drag = tree.drag.clone();
    assert!(drag.active, "the drag still runs");
    assert!(!drag.ending);
}

/// The two registrations (0x0060F9A0, 0x0060FA30) go to separate handlers: a drag started and then stopped before
/// the host's turn is left ended, not still beginning.
#[test]
fn register_handler_stop_dragging_message_0x0060fa30_ends_a_drag_the_start_handler_began() {
    let mut tree = Tree::default();
    assert!(tree.drag_message("GUI.StartDragging 1 2"));
    assert!(tree.drag_message("GUI.StopDragging"));
    let drag = tree.drag.clone();
    assert!(!drag.active);
    assert!(drag.ending);
    assert!(!drag.beginning, "the begin is withdrawn");
}

/// `HandleMessage_StopDraggingMessage` 0x0060F5E0 passes the message's bool byte (+4, 0x0060F64C) as the GFx bool
/// of `StopExternalDrag`: a byte not 0 is true, and a message with no value (`CreateDefault` 0x00607F10) false.
/// 0x0060F5E0 also takes Tooltips off the manager's drag list (`StopDragging` 0x005129F0): the list is made from
/// `GUI.Dragging`, which the stop clears whatever its bool, and the message is handled either way (returns 1).
#[test]
fn handle_message_stop_dragging_message_passes_the_messages_bool() {
    for (message, value) in [
        ("GUI.StopDragging 1", true),
        ("GUI.StopDragging 0", false),
        ("GUI.StopDragging 37", true),
        ("GUI.StopDragging", false),
    ] {
        let mut tree = Tree::default();
        assert!(tree.drag_message("GUI.StartDragging 1 2"));
        assert!(tree.drag_message(message), "{message} handled");
        let drag = tree.drag.clone();
        assert_eq!(drag.end_value, value, "{message}");
        assert!(!drag.active);
    }
}

/// A script's cutscene, like a conversation, closes the HUD (OnGameModeChanged 0x0060BC60 → CloseHud 0x00606CF0):
/// no approval notice and no floaty text is up in it, and both come back with the explore mode.
#[test]
fn a_cutscene_closes_the_notices_and_the_floaty_layer() {
    let hud = |mode| Tree {
        front_end: 2,
        game_mode: mode,
        hud: crate::gui::views::hud_on_mode(mode, false, false, 0),
        ..Tree::default()
    };
    for mode in [GameMode::Cutscene, GameMode::Dialog] {
        let t = hud(mode);
        assert!(!t.screen_open("notifications"), "{mode:?}");
        assert!(!t.screen_open("floatylayer"), "{mode:?}");
    }
    let t = hud(GameMode::Explore);
    assert!(t.screen_open("notifications") && t.screen_open("floatylayer"));
}

/// `ShowConversation` (0x00610860) is `ShowScene(4)` alone: the cut's enter brings up the Conversation scene, not
/// the Slideshow (0x30, slot 0x90's 0x00610880), and the HUD is not brought up with it.
#[test]
fn show_conversation_0x00610860_shows_the_conversation_scene_alone() {
    let t = Tree {
        front_end: IN_GAME,
        game_mode: GameMode::Cutscene,
        hud: crate::gui::views::hud_on_mode(GameMode::Cutscene, false, false, 0),
        ..Tree::default()
    };
    assert!(t.screen_open("conversation"));
    assert!(!t.screen_open("slideshow"));
    for name in HUD_MOVIES {
        assert!(!t.screen_open(name), "{name} up in a cutscene");
    }
}

/// A dialogue mode's tree in the game, its conversation a slideshow's or not.
fn dialog_tree(slideshow: bool) -> Tree {
    Tree {
        front_end: IN_GAME,
        game_mode: GameMode::Dialog,
        hud: crate::gui::views::hud_on_mode(GameMode::Dialog, false, false, 0),
        conversation: Some(crate::gui::views::ConversationView {
            slideshow,
            ..Default::default()
        }),
        ..Tree::default()
    }
}

/// `GameModeDialog::EndConversation` (0x0068F640) calls the GUI's slot 0x8C (0x0068F697), `CloseConversation`
/// (0x00610870, `CloseScene(4)`): the conversation scene up in dialogue mode goes once the mode is left for
/// explore.
#[test]
fn end_conversation_0x0068f640_closes_the_conversation_scene() {
    assert!(dialog_tree(false).screen_open("conversation"));
    let left = Tree {
        front_end: IN_GAME,
        game_mode: GameMode::Explore,
        hud: crate::gui::views::hud_on_mode(GameMode::Explore, false, false, 0),
        ..Tree::default()
    };
    assert!(!left.screen_open("conversation"));
}

/// `ShowSlideshow` (0x00610880) is `ShowScene(0x30)` (PUSH 0x30 at 0x00610885, slot +0x34): a slideshow's
/// conversation brings up the Slideshow scene in the Conversation's place.
#[test]
fn show_slideshow_0x00610880_shows_the_slideshow_in_the_conversations_place() {
    let t = dialog_tree(true);
    assert!(t.screen_open("slideshow"));
    assert!(!t.screen_open("conversation"));
}

/// A selection posts Conversation.HandleResponseSelection even on the last slide (0x0068D168). When
/// DialogueMode::close takes the conversation but the controller has yet to switch modes, scene 4 must
/// still be absent, both for callback delivery and for GUI_OPENED.
#[test]
fn the_last_slide_does_not_open_the_conversation_movie_before_leaving_dialogue() {
    let mut tree = dialog_tree(true);
    assert!(tree.screen_open("slideshow"));
    tree.conversation = None;
    assert_eq!(tree.game_mode, GameMode::Dialog);
    assert!(!tree.screen_open("conversation"));
    assert!(!tree.scenes_up().iter().any(|&(id, _)| id == scenes::CONVERSATION));
    tree.game_mode = GameMode::Cutscene;
    assert!(tree.screen_open("conversation"), "a cut still needs its subtitles");
}

/// 0x00610880 shows scene 0x30, not 4: the scenes the scripts are told of (ShowScene's GUI_OPENED) hold the
/// slideshow's.
#[test]
fn show_slideshow_0x00610880_reports_scene_0x30_not_4() {
    let up = dialog_tree(true).scenes_up();
    assert!(up.contains(&(scenes::SLIDESHOW, false)));
    assert!(!up.iter().any(|&(id, _)| id == scenes::CONVERSATION));
}

/// Slot 0x90 (0x00610880) is the forced conversation's alone: an unforced one takes slot 0x88's `ShowScene(4)`, the
/// Conversation scene, and no slideshow.
#[test]
fn show_slideshow_0x00610880_is_not_shown_for_an_unforced_conversation() {
    let t = dialog_tree(false);
    assert!(t.screen_open("conversation"));
    assert!(!t.screen_open("slideshow"));
    let up = t.scenes_up();
    assert!(up.contains(&(scenes::CONVERSATION, false)));
    assert!(!up.iter().any(|&(id, _)| id == scenes::SLIDESHOW));
}

/// `OnGameModeChanged` (0x0060BC60) run on an interface in `mode` with the screens as given: the HUD and whether it
/// was closed, and the tree the movies read with them.
fn switched(mode: GameMode, panel: bool, popup: bool, loading_kind: i32, training: bool) -> (Interface, Tree) {
    let mut ui = Interface {
        full_screen_panel: panel,
        popup_up: popup,
        loading_kind,
        ..Interface::default()
    };
    ui.on_game_mode_changed(mode);
    let tree = Tree {
        front_end: IN_GAME,
        game_mode: mode,
        hud: ui.hud,
        training,
        ..Tree::default()
    };
    (ui, tree)
}

/// The five the kept HUD shows (0x28, 0x1C, 0x2A, 0x2B, 0x29 by ShowScene) and the two it hides (0x2F, 0x2C).
const KEPT_SHOWN: [&str; 5] = ["navbar", "armycontrol", "minimap", "portraits", "quickbar"];
const KEPT_HIDDEN: [&str; 2] = ["floatylayer", "notifications"];

fn assert_kept(ui: &Interface, tree: &Tree, what: &str) {
    assert_eq!(ui.hud, Hud::Panel, "{what}");
    assert!(!ui.hud_closed, "{what}: hidden, not closed");
    for name in KEPT_SHOWN {
        assert!(tree.screen_open(name), "{name} down: {what}");
    }
    for name in KEPT_HIDDEN {
        assert!(!tree.screen_open(name), "{name} up: {what}");
    }
}

/// 0x0060BC75/0x0060BC82: explore and combat show the HUD (`ShowHud`, slot 0x6C), all seven up, panel or box or
/// not.
#[test]
fn on_game_mode_changed_0x0060bc60_shows_the_hud_in_explore_and_combat() {
    for mode in [GameMode::Explore, GameMode::Combat] {
        for (panel, popup) in [(false, false), (true, false), (false, true), (true, true)] {
            let (ui, tree) = switched(mode, panel, popup, 0, false);
            assert_eq!(ui.hud, Hud::Up, "{mode:?}");
            assert!(!ui.hud_closed, "{mode:?}");
            for name in HUD_MOVIES {
                assert!(tree.screen_open(name), "{name} down in {mode:?}");
            }
        }
    }
}

/// 0x0060BD95..0x0060BDCA: with a training mode under way, explore and combat hide the alerts (`HideScene(0x2C)`)
/// after the show; the other six stay up. Without one the alerts are up.
#[test]
fn on_game_mode_changed_0x0060bc60_training_hides_the_alerts_in_explore_and_combat() {
    for mode in [GameMode::Explore, GameMode::Combat] {
        let (_, tree) = switched(mode, false, false, 0, true);
        assert!(!tree.screen_open("notifications"), "{mode:?}");
        for name in HUD_MOVIES.iter().filter(|n| **n != "notifications") {
            assert!(tree.screen_open(name), "{name} down in {mode:?}");
        }
        let (_, tree) = switched(mode, false, false, 0, false);
        assert!(tree.screen_open("notifications"), "{mode:?}");
    }
}

/// 0x0060BC88..0x0060BC9F: the GUI mode and creation with a full-screen panel up keep the HUD over it: five shown,
/// the floaty layer and the alerts hidden, nothing closed.
#[test]
fn on_game_mode_changed_0x0060bc60_a_panel_keeps_the_hud_in_the_gui_mode_and_creation() {
    for mode in [GameMode::Gui, GameMode::CharGen] {
        let (ui, tree) = switched(mode, true, false, 0, false);
        assert_kept(&ui, &tree, &format!("{mode:?} over a panel"));
    }
    // No other mode asks of the panels.
    let (ui, _) = switched(GameMode::Dialog, true, false, 0, false);
    assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, true));
}

/// 0x0060BCA6..0x0060BCB4: a box (+0x1FA) keeps the HUD in the GUI mode alone; creation with a box and no panel
/// closes it.
#[test]
fn on_game_mode_changed_0x0060bc60_a_box_keeps_the_hud_in_the_gui_mode_only() {
    let (ui, tree) = switched(GameMode::Gui, false, true, 0, false);
    assert_kept(&ui, &tree, "GUI mode under a box");
    let (ui, tree) = switched(GameMode::CharGen, false, true, 0, false);
    assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, true));
    for name in HUD_MOVIES {
        assert!(!tree.screen_open(name), "{name} up in creation under a box");
    }
}

/// 0x0060BCB8..0x0060BCDE: the loading mode keeps the HUD for a load of kind 3 (a save's) and closes it for any
/// other.
#[test]
fn on_game_mode_changed_0x0060bc60_a_saves_load_keeps_the_hud() {
    let kept = crate::gui::views::LOADING_KIND_HUD_KEPT;
    let (ui, tree) = switched(GameMode::Loading, false, false, kept, false);
    assert_kept(&ui, &tree, "a save's load");
    for kind in [0, 1, 2, 4, 7] {
        let (ui, _) = switched(GameMode::Loading, false, false, kind, false);
        assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, true), "load kind {kind}");
    }
    // The kind is asked of the loading mode alone.
    let (ui, _) = switched(GameMode::Dialog, false, false, kept, false);
    assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, true));
}

/// 0x0060BCF0..0x0060BD0A: with nothing keeping it, the GUI mode hides the HUD (`HideHud`, slot 0x74), its movies
/// kept, and every other mode closes it (`CloseHud`, slot 0x70), its movies dropped.
#[test]
fn on_game_mode_changed_0x0060bc60_hides_in_the_gui_mode_and_closes_elsewhere() {
    let (ui, tree) = switched(GameMode::Gui, false, false, 0, false);
    assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, false));
    for name in HUD_MOVIES {
        assert!(!tree.screen_open(name), "{name} up in the GUI mode");
    }
    for mode in [
        GameMode::Dead,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::FlyCam,
        GameMode::Fixed,
        GameMode::Pregame,
        GameMode::Loading,
        GameMode::Movie,
        GameMode::CharGen,
        GameMode::PartyPicker,
    ] {
        let (ui, tree) = switched(mode, false, false, 0, false);
        assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, true), "{mode:?}");
        for name in HUD_MOVIES {
            assert!(!tree.screen_open(name), "{name} up in {mode:?}");
        }
    }
}

/// `SetTrainingMode` (0x00692E90) runs the mode change again after a change (0x0069316A): in explore the alerts go
/// with training on and come back with it off, the HUD shown throughout.
#[test]
fn on_game_mode_changed_0x0060bc60_follows_a_training_change() {
    let (mut ui, mut tree) = switched(GameMode::Explore, false, false, 0, false);
    assert!(tree.screen_open("notifications"));
    tree.training = true;
    ui.on_game_mode_changed(GameMode::Explore);
    tree.hud = ui.hud;
    assert_eq!(ui.hud, Hud::Up);
    assert!(!tree.screen_open("notifications"));
    assert!(tree.screen_open("quickbar"));
    tree.training = false;
    ui.on_game_mode_changed(GameMode::Explore);
    tree.hud = ui.hud;
    assert!(tree.screen_open("notifications"));
}

/// `CloseHud` (0x00606CF0) closes all seven of the HUD's scenes by slot 0x38 (0x2F, 0x28, 0x1C, 0x2A, 0x2B, 0x29,
/// 0x2C), not the floaty layer and the alerts alone: in every mode the switch sends to it none of [`HUD_MOVIES`] is
/// up and the HUD is marked closed (its movies dropped). Back in explore all seven are up again.
#[test]
fn close_hud_0x00606cf0_closes_all_seven_hud_scenes() {
    let tree = |mode| Tree {
        front_end: IN_GAME,
        game_mode: mode,
        hud: crate::gui::views::hud_on_mode(mode, false, false, 0),
        ..Tree::default()
    };
    for mode in [
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::Dead,
        GameMode::CharGen,
        GameMode::Loading,
    ] {
        let t = tree(mode);
        assert_eq!(t.hud, Hud::Down, "{mode:?}");
        assert!(crate::gui::views::hud_closed_on_mode(mode, t.hud), "{mode:?}");
        for name in HUD_MOVIES {
            assert!(!t.screen_open(name), "{name} up in {mode:?}");
        }
    }
    let t = tree(GameMode::Explore);
    assert!(!crate::gui::views::hud_closed_on_mode(GameMode::Explore, t.hud));
    for name in HUD_MOVIES {
        assert!(t.screen_open(name), "{name} down in explore");
    }
}

/// `GameModeCutscene::Leave` (0x00692450) calls the GUI's slot 0x8C (0x0069260E), `CloseConversation` (0x00610870,
/// `CloseScene(4)`): the conversation scene its enter showed (slot 0x88, `ShowScene(4)`) goes as the cut is left
/// for explore. `GameModeCutscene::Enter` (0x00692980) calls the GUI's slot 0x88 (0x00692BE7), `ShowScene(4)`
/// (0x00610860): the conversation scene, down in explore, is up once the cut's mode is entered.
#[test]
fn enter_0x00692980_shows_and_leave_0x00692450_closes_the_conversation_scene() {
    let tree = |mode| Tree {
        front_end: 2,
        game_mode: mode,
        hud: crate::gui::views::hud_on_mode(mode, false, false, 0),
        ..Tree::default()
    };
    assert!(!tree(GameMode::Explore).screen_open("conversation"));
    assert!(tree(GameMode::Cutscene).screen_open("conversation"));
}

/// `GUIBookback::RegisterMessageHandlers` (0x00717530) registers ShowBookContents to its handler 0x00716A40
/// (0x007172A0): the message is taken and the pages may show. ShowBookFront is registered to 0x007170C0
/// (0x00717320): the front is shown.
#[test]
fn register_message_handlers_0x00717530_routes_show_book_contents_and_front() {
    let mut tree = Tree::default();
    let world = World::default();
    assert!(!tree.bookback.show_contents);
    assert!(tree.book_message(
        "GUIBookback.ShowBookContents",
        world.world_map().travel_state().number()
    ));
    assert!(tree.bookback.show_contents);
    assert!(tree.book_message("GUIBookback.ShowBookFront", world.world_map().travel_state().number()));
    assert!(tree.bookback.front_up);
}

/// The ShowBookFront handler (0x007170C0) takes the message even when it does not show the front, while the world
/// map travels to an event.
#[test]
fn register_message_handlers_0x00717530_show_book_front_is_taken_while_travelling() {
    let mut tree = Tree::default();
    let mut world = World::default();
    world.world_map_complete_random_encounter();
    assert!(tree.book_message("GUIBookback.ShowBookFront", world.world_map().travel_state().number()));
    assert!(!tree.bookback.front_up);
}

/// HideBookFront is registered to 0x00717100 (0x007173A0): the front is hidden. HideBookBack is registered to
/// 0x00717120 (0x00717420): with no book screen up, the back is hidden.
#[test]
fn register_message_handlers_0x00717530_routes_hide_book_front_and_back() {
    let mut tree = Tree::default();
    let world = World::default();
    tree.bookback.front_up = true;
    assert!(tree.book_message("GUIBookback.HideBookFront", world.world_map().travel_state().number()));
    assert!(!tree.bookback.front_up);
    tree.bookback.back_up = true;
    assert!(tree.book_message("GUIBookback.HideBookBack", world.world_map().travel_state().number()));
    assert!(!tree.bookback.back_up);
}

/// `HideBookFrontMessage` 0x00717100 always answers handled (`MOV AL,1` at 0x00717114), the front up or not, under
/// either of its names.
#[test]
fn hide_book_front_message_0x00717100_is_always_handled() {
    for message in [
        "HideBookFront",
        "HideBookFrontMessage",
        "GUIBookback.HideBookFrontMessage",
    ] {
        for front_up in [false, true] {
            let mut tree = Tree::default();
            tree.bookback.front_up = front_up;
            assert!(tree.book_message(message, 0), "{message} front_up {front_up}");
            assert!(!tree.bookback.front_up);
        }
    }
}

/// Only those four are registered for GUIBookback: any other message is not the book's, and leaves it as it was.
#[test]
fn register_message_handlers_0x00717530_registers_only_the_four() {
    let mut tree = Tree::default();
    let world = World::default();
    assert!(!tree.book_message("GUIBookback.SetShowBlack", world.world_map().travel_state().number()));
    assert!(!tree.book_message("ShowBookBack", world.world_map().travel_state().number()));
    assert_eq!(tree.bookback, BookBack::default());
}

/// `GUIBookback::RegisterClass` (0x00717560) ends in RegisterMessageHandlers (0x0071759D): once the class is
/// registered, each of the book's four messages is taken by its handler (the cases above, one after another on one
/// book).
#[test]
fn register_class_0x00717560_leaves_the_four_messages_routed() {
    let mut tree = Tree::default();
    let world = World::default();
    let travel = world.world_map().travel_state().number();
    assert!(tree.book_message("GUIBookback.ShowBookContents", travel));
    assert!(tree.book_message("GUIBookback.ShowBookFront", travel));
    assert!(tree.bookback.show_contents);
    assert!(tree.bookback.front_up);
    assert!(tree.book_message("GUIBookback.HideBookFront", travel));
    assert!(!tree.bookback.front_up);
    tree.bookback.back_up = true;
    assert!(tree.book_message("GUIBookback.HideBookBack", travel));
    assert!(!tree.bookback.back_up);
}

/// The registration is done once (s_classInfo checked at 0x00717580): a message sent again goes to the same one
/// handler, and leaves the book as the first one did.
#[test]
fn register_class_0x00717560_registers_each_handler_once() {
    let mut once = Tree::default();
    let mut twice = Tree::default();
    let world = World::default();
    for name in ["GUIBookback.ShowBookContents", "GUIBookback.ShowBookFront"] {
        assert!(once.book_message(name, world.world_map().travel_state().number()));
        assert!(twice.book_message(name, world.world_map().travel_state().number()));
        assert!(twice.book_message(name, world.world_map().travel_state().number()));
    }
    assert_eq!(once.bookback, twice.bookback);
    for name in ["GUIBookback.HideBookFront", "GUIBookback.HideBookBack"] {
        assert!(once.book_message(name, world.world_map().travel_state().number()));
        assert!(twice.book_message(name, world.world_map().travel_state().number()));
        assert!(twice.book_message(name, world.world_map().travel_state().number()));
    }
    assert_eq!(once.bookback, twice.bookback);
}

/// A hero chosen in the list is the current hero before the frame's messages run (#328): the Load scene the
/// movie plays right after its send reads the new name. An index past the list leaves the hero.
#[test]
fn a_hero_selected_is_current_at_once() {
    let mut tree = Tree::default();
    tree.saves.hero = "Lyna".into();
    for name in ["Lyna", "Leliana"] {
        tree.saves.heroes.push(crate::gui::tree::HeroEntry {
            name: name.into(),
            folder: name.into(),
            ..Default::default()
        });
    }
    tree.hero_selected("SaveLoad.SelectHero 1");
    assert_eq!(tree.saves.hero, "Leliana");
    tree.hero_selected("SaveLoad.SelectHero 5");
    assert_eq!(tree.saves.hero, "Leliana");
    tree.hero_selected("SaveLoad.LoadGame 1 0");
    assert_eq!(tree.saves.hero, "Leliana");
}

/// A tree whose hero list holds two heroes (each Name unlike its folder), the first chosen.
fn two_heroes() -> Tree {
    let mut tree = Tree::default();
    for (name, folder) in [
        ("Lyna: the Dalish", "Lyna_ the Dalish"),
        ("Aedan: Cousland", "Aedan_ Cousland"),
    ] {
        tree.saves.heroes.push(crate::gui::tree::HeroEntry {
            name: name.into(),
            folder: folder.into(),
            ..Default::default()
        });
    }
    tree.saves.hero = "Lyna_ the Dalish".into();
    tree
}

/// A hero entry whose Name and folder are `name`.
fn hero_entry(name: &str) -> crate::gui::tree::HeroEntry {
    crate::gui::tree::HeroEntry {
        name: name.into(),
        folder: name.into(),
        ..Default::default()
    }
}

/// [`two_heroes`] on the load screen, with a save of the hero chosen listed.
fn two_heroes_listed() -> Tree {
    let mut tree = two_heroes();
    tree.saves.mode = 2;
    tree.saves.files.push(crate::gui::tree::SaveEntry {
        name: "Before the tower".into(),
        ..Default::default()
    });
    tree
}

/// 0x006D0890 → `RefreshHeroes(0)` (CALL at 0x006D0892): `ClearHeroList` (0x006CE9D0, the call at 0x006CFBA1)
/// empties the list before it is made again, so it holds the heroes made now alone, in the order made; a hero no
/// longer found is gone, and none found leaves it empty.
#[test]
fn handle_message_refresh_heroes_message_0x006d0890_makes_the_hero_list_again_whole() {
    let mut tree = two_heroes_listed();
    tree.handle_message_refresh_heroes_message(vec![hero_entry("Leliana"), hero_entry("Lyna_ the Dalish")]);
    assert_eq!(
        tree.saves.heroes.iter().map(|h| h.folder.as_str()).collect::<Vec<_>>(),
        ["Leliana", "Lyna_ the Dalish"]
    );
    tree.handle_message_refresh_heroes_message(Vec::new());
    assert!(tree.saves.heroes.is_empty());
}

/// 0x006D0890 pushes 0 for `RefreshHeroes`' import flag and makes no ImportEnabled call (0x006D08A0 does both): the
/// creation screen's import stays as it was, even with no hero found. It writes nothing but the hero list (no
/// `ChooseHero` 0x006CBF10, no `RefreshSaves` 0x006D1160): the hero chosen stays, even where it is no longer in the
/// list, and so do the mode and the saves listed. It answers 1 (`MOV AL, 1` at 0x006D0897) whether or not a hero is
/// found: the message is handled.
#[test]
fn handle_message_refresh_heroes_message_0x006d0890_writes_only_the_list_and_is_handled() {
    for import in [true, false] {
        let mut tree = two_heroes_listed();
        tree.chargen_import = import;
        assert!(tree.handle_message_refresh_heroes_message(Vec::new()));
        assert_eq!(tree.chargen_import, import);
        assert!(tree.handle_message_refresh_heroes_message(vec![hero_entry("Leliana")]));
        assert_eq!(tree.chargen_import, import);
    }

    let mut tree = two_heroes_listed();
    tree.saves.hero_name = Some("Lyna".into());
    tree.handle_message_refresh_heroes_message(vec![hero_entry("Aedan_ Cousland")]);
    assert_eq!(tree.saves.hero, "Lyna_ the Dalish");
    assert_eq!(tree.saves.hero_name.as_deref(), Some("Lyna"));
    assert_eq!(tree.saves.mode, 2);
    assert_eq!(
        tree.saves.files.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        ["Before the tower"]
    );
}

/// 0x006D1790 after 0x006D0890: `SelectHero`'s index is into the list as made again, so it takes the new list's
/// hero.
#[test]
fn handle_message_select_hero_message_0x006d1790_indexes_the_list_made_again() {
    let mut tree = two_heroes_listed();
    tree.handle_message_refresh_heroes_message(vec![hero_entry("Leliana"), hero_entry("Sten")]);
    tree.handle_message_select_hero_message("SaveLoad.SelectHero 1", |_| {});
    assert_eq!(tree.saves.hero, "Sten");
}

/// 0x006D1790: an index inside the list (0x006D179D, 0x006D17C6) makes its hero current, CurrentHeroDir its folder
/// (+0x98, 0x006D1817) and CurrentHero its Name (+0x70, 0x006D17EB).
#[test]
fn handle_message_select_hero_message_0x006d1790_takes_the_hero_at_the_index() {
    let mut tree = two_heroes();
    tree.handle_message_select_hero_message("SaveLoad.SelectHero 1", |_| {});
    assert_eq!(tree.get("SaveLoad.CurrentHeroDir").as_deref(), Some("Aedan_ Cousland"));
    assert_eq!(tree.get("SaveLoad.CurrentHero").as_deref(), Some("Aedan: Cousland"));
    tree.handle_message_select_hero_message("SaveLoad.SelectHero 0", |_| {});
    assert_eq!(tree.saves.hero, "Lyna_ the Dalish");
    assert_eq!(tree.saves.current_hero(), "Lyna: the Dalish");
}

/// `ChooseHero` (0x006CBF10) in play gives CurrentHero the party's hero's own name (0x006CC016), which the movie
/// reads as `SaveLoad.CurrentHero`; a hero then selected in the list (0x006D1790) puts its Name over it
/// (0x006D17EB), and a bad index leaves the party's.
#[test]
fn handle_message_select_hero_message_0x006d1790_takes_the_listed_name_over_the_party_heros() {
    let mut tree = two_heroes();
    tree.saves.choose_hero(Some(crate::gui::views::PartyHero {
        folder: "Tabris_".into(),
        name: "Tabris!".into(),
    }));
    assert_eq!(tree.get("SaveLoad.CurrentHero").as_deref(), Some("Tabris!"));
    assert_eq!(tree.get("SaveLoad.CurrentHeroDir").as_deref(), Some("Tabris_"));
    tree.handle_message_select_hero_message("SaveLoad.SelectHero 9", |_| {});
    assert_eq!(tree.get("SaveLoad.CurrentHero").as_deref(), Some("Tabris!"));
    tree.handle_message_select_hero_message("SaveLoad.SelectHero 1", |_| {});
    assert_eq!(tree.get("SaveLoad.CurrentHero").as_deref(), Some("Aedan: Cousland"));
    assert_eq!(tree.get("SaveLoad.CurrentHeroDir").as_deref(), Some("Aedan_ Cousland"));
}

/// SelectHero (0x006D1790) always reports handled and refreshes saves once
/// after selection. Out-of-range indices leave both the name and directory alone.
#[test]
fn select_hero_refreshes_the_selected_folder_even_for_invalid_indices() {
    for index in [-1, 0, 1, 2, 5, 7, 9] {
        let mut tree = two_heroes();
        let (folder, name) = if index == 1 {
            ("Aedan_ Cousland", "Aedan: Cousland")
        } else {
            ("Lyna_ the Dalish", "Lyna: the Dalish")
        };
        let mut seen = Vec::new();
        let message = format!("SaveLoad.SelectHero {index}");
        assert!(tree.handle_message_select_hero_message(&message, |t| seen.push(t.saves.hero.clone())));
        assert_eq!(seen, [folder], "{message}");
        assert_eq!(tree.saves.hero, folder, "{message}");
        assert_eq!(tree.saves.current_hero(), name, "{message}");
    }
}

/// 0x006D1790 calls no `RefreshHeroes` (0x006CFB60): the hero list is left as it was.
#[test]
fn handle_message_select_hero_message_0x006d1790_leaves_the_hero_list() {
    let mut tree = two_heroes();
    let before: Vec<(String, String)> = tree
        .saves
        .heroes
        .iter()
        .map(|h| (h.name.clone(), h.folder.clone()))
        .collect();
    tree.handle_message_select_hero_message("SaveLoad.SelectHero 1", |_| {});
    let after: Vec<(String, String)> = tree
        .saves
        .heroes
        .iter()
        .map(|h| (h.name.clone(), h.folder.clone()))
        .collect();
    assert_eq!(before, after);
}

/// `HandleMessage_SaveGameMessage` (0x006D1C60) once its save is begun: the description emptied (0x006D1E1D), then
/// `SetMode(0)` (0x006D1E23): the mode 0, the list emptied and the open slot -1. The hero chosen stays.
#[test]
fn handle_message_save_game_message_0x006d1c60_begun_empties_the_name_and_sets_mode_0() {
    let mut t = Tree::default();
    assert!(t.set_attribute(Tree::SAVE_NAME, "Before the Landsmeet"));
    t.saves.mode = crate::gui::panels::saves::MODE_SAVE;
    t.saves.open_slot = 4;
    t.saves.hero = "Surana".to_owned();
    t.saves.files.push(crate::gui::views::SaveEntry::default());
    t.save_game_begun();
    assert_eq!(t.get(Tree::SAVE_NAME).as_deref(), Some(""));
    assert_eq!(t.saves.mode, crate::gui::panels::saves::MODE_NONE);
    assert!(t.saves.files.is_empty());
    assert_eq!(t.saves.open_slot, crate::gui::views::SaveView::CLEARED_SLOT);
    assert_eq!(t.saves.hero, "Surana");
}

/// A tree with `screen` up and `pushed` over it.
fn stacked(screen: Screen, pushed: &[Screen]) -> Tree {
    let mut t = Tree {
        front_end: 2,
        ..Tree::default()
    };
    t.full_screens.show_and_push(screen);
    for s in pushed {
        t.full_screens.show_and_push(*s);
    }
    t
}

/// The mode is finished first (`FinishFullScreenGUIForMode` 0x0060B200, the CALL at 0x0060B2E3): in character
/// creation with the hero's folder made, the controller's next update leaves creation for the base mode.
#[test]
fn handle_message_hide_full_screen_gui_message_0x0060b2e0_finishes_character_creation() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.set_game_mode(GameMode::CharGen, false);
    world.tick(0.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::CharGen);
    let mut t = stacked(Screen::LevelUp, &[]);
    t.handle_message_hide_full_screen_gui_message(&mut world, true);
    assert!(!world.interface().chargen.is_interruptible());
    world.tick(0.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
}

/// In character creation with the hero's folder not made (`SaveGame::CreateCharacterFolder` false, the JZ at
/// 0x0060B235) creation is not finished; the screens are popped all the same (the CALL at 0x0060B2EF).
#[test]
fn handle_message_hide_full_screen_gui_message_0x0060b2e0_without_the_folder_only_pops() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.set_game_mode(GameMode::CharGen, false);
    world.tick(0.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::CharGen);
    let mut t = stacked(Screen::LevelUp, &[]);
    assert!(t.handle_message_hide_full_screen_gui_message(&mut world, false));
    assert!(world.interface().chargen.is_interruptible(), "creation is not finished");
    assert!(!t.any_screen(), "the screen is closed all the same");
    world.tick(0.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::CharGen);
}

/// 0x0064CB50 clears ShowStartMenuContents. Only Update 0x0064CD20 can publish readiness.
#[test]
fn proof_camera_pregame_hides_contents_until_ready_update() {
    let mut t = Tree::default();
    t.game_mode_pregame_enter("en-us", |_| false);
    assert_eq!(t.get("GameMode.ShowStartMenuContents").as_deref(), Some("0"));
}

/// GameModePregame::Enter 0x0064CB50 pushes any supplied scene id other than -1 at 0x0064CCD7.
#[test]
fn proof_camera_pregame_pushes_a_noncredits_initial_scene() {
    let mut t = Tree {
        pregame_scene: Screen::Skills,
        ..Tree::default()
    };
    t.game_mode_pregame_enter("en-us", |_| false);
    assert!(t.up(Screen::Skills));
}

/// GameModeGUI::Enter 0x007187D0 clears CloseSceneCompletely until SetFinished 0x00717BA0.
#[test]
fn proof_camera_gui_scene_is_open_until_finished() {
    let t = Tree {
        game_mode: GameMode::Gui,
        ..Tree::default()
    };
    assert_eq!(t.get("GameMode.CloseSceneCompletely").as_deref(), Some("0"));
}

/// Only `GameModeGUI` registers `GameMode.CloseSceneCompletely` (`gp_saveload.gfx` tests its presence to decide
/// whether to show the "lose unsaved progress" confirmation popup). In `Pregame` (Main Menu) and `Dead` (Death
/// Screen), the token must be absent (`None` -> `null`), even if a prior in-game session left `gui_finished == true`;
/// deferred in-game closes (`Explore`/`Fixed` with `gui_finished == true`) still read `"1"`.
#[test]
fn close_scene_completely_is_absent_in_pregame_and_dead_modes() {
    for mode in [GameMode::Pregame, GameMode::Dead] {
        for gui_finished in [false, true] {
            let t = Tree {
                game_mode: mode,
                gui_finished,
                ..Tree::default()
            };
            assert_eq!(
                t.get("GameMode.CloseSceneCompletely"),
                None,
                "{mode:?} gui_finished={gui_finished}"
            );
        }
    }
    let closing = Tree {
        game_mode: GameMode::Explore,
        gui_finished: true,
        ..Tree::default()
    };
    assert_eq!(closing.get("GameMode.CloseSceneCompletely").as_deref(), Some("1"));
}

/// `SetValue` 0x0051BD40 sets the attribute from text as its type takes it: a number by the CRT's `wcstod` (a NaN, no
/// digits, is 0), a string as it is (a save named NaN keeps its name, `SaveLoadProxy::HandleMessage` 0x006D1C60).
#[test]
fn set_value_reads_nan_as_a_number_only_for_a_number_attribute() {
    let mut t = Tree::default();
    t.set_attribute("Party.QuickbarExpandValue", "NaN");
    assert_eq!(t.quickbar_expand, 0.0);
    t.set_attribute("Player.MapZoom", "NaN");
    assert_eq!(t.map_zoom, 0.0);
    t.set_attribute(Tree::SAVE_NAME, "NaN");
    assert_eq!(t.get(Tree::SAVE_NAME).as_deref(), Some("NaN"));
    // The GUI system's int (0x00613B40, +0x258): Quickbar.as's layout sum before the layout is made.
    t.set_attribute("GUI.QuickbarXMax", "NaN");
    assert_eq!(t.get("GUI.QuickbarXMax").as_deref(), Some("0"));
    t.set_attribute("GUI.QuickbarXMax", "1234.5");
    assert_eq!(t.get("GUI.QuickbarXMax").as_deref(), Some("1234"));
    // `SmartData::Attribute<int>::SetFromText` (0x004133C0 -> `wstringstream >> int` 0x004110F0): extraction failure
    // leaves the previous integer value intact rather than zeroing it.
    t.set_attribute("GUI.QuickbarXMax", "NaN");
    assert_eq!(t.get("GUI.QuickbarXMax").as_deref(), Some("1234"));
    t.set_attribute("GUI.QuickbarXMax", "99999999999999999999");
    assert_eq!(t.get("GUI.QuickbarXMax").as_deref(), Some("1234"));
    // `GUI.SelectedBookPage` defaults to `-1` and keeps `-1` on failed parse.
    t.set_attribute("GUI.SelectedBookPage", "NaN");
    assert_eq!(t.get("GUI.SelectedBookPage").as_deref(), Some("-1"));
    t.set_attribute("GUI.SelectedBookPage", "5");
    assert_eq!(t.get("GUI.SelectedBookPage").as_deref(), Some("5"));
    t.set_attribute("GUI.SelectedBookPage", "invalid");
    assert_eq!(t.get("GUI.SelectedBookPage").as_deref(), Some("5"));
}

/// `armycontrol` and `floatylayer` belong to the in-game HUD (`ShowHud` 0x00606CA0) and stay hidden whenever
/// `front_end != IN_GAME` (start menu, character creation, or opening movie).
#[test]
fn armycontrol_and_floatylayer_are_hidden_outside_in_game_front_end() {
    for front_end in [START_MENU, CREATION, 3] {
        let t = Tree {
            front_end,
            game_mode: GameMode::Explore,
            hud: Hud::Up,
            ..Tree::default()
        };
        assert!(!t.screen_open("armycontrol"), "front_end={front_end}");
        assert!(!t.screen_open("floatylayer"), "front_end={front_end}");
    }
    let in_game = Tree {
        front_end: IN_GAME,
        game_mode: GameMode::Explore,
        hud: Hud::Up,
        ..Tree::default()
    };
    assert!(in_game.screen_open("armycontrol"));
    assert!(in_game.screen_open("floatylayer"));
}

/// `SetValue("GUI.SelectedChar", <id>)` (used by `store.gfx`'s `ComparePicker.SetGUISelectedMember`) updates the
/// selected character via `Tree::set_selected_char` without caching a text override in `written`, immediately
/// updating `GUI.SelectedChar.Name`, `GUI.SelectedChar.Equipment.<slot>`, and token observers for both active party
/// members and inactive `Party.PoolMembers` companions.
#[test]
fn set_value_gui_selected_char_updates_selection_and_equipment_immediately() {
    use crate::gui::tree::observer::TokenObserver;
    use crate::gui::views::Member;

    let equipped = |id, name: &str, item_id, item_name: &str| {
        let mut m = Member {
            id,
            name: name.into(),
            ..Member::default()
        };
        m.equipment.insert(
            0,
            ItemView {
                id: item_id,
                name: item_name.into(),
                ..ItemView::default()
            },
        );
        m
    };
    let hero = equipped(4, "Hero", 101, "Hero Sword");
    let alistair = equipped(5, "Alistair", 102, "Alistair Sword");
    let sten = equipped(8, "Sten", 103, "Sten Greatsword");
    let wynne = equipped(9, "Wynne", 104, "Wynne Staff");

    let mut t = Tree {
        members: vec![hero.clone(), alistair.clone()],
        pool_members: vec![hero, alistair, sten, wynne],
        last_controlled: 4,
        ..Tree::default()
    };
    t.file_lists();

    let mut name_obs = TokenObserver::new("GUI.SelectedChar.Name", 0.0);
    assert!(name_obs.update(t.walk("GUI.SelectedChar.Name"), 0.0));
    assert_eq!(name_obs.told(), Some("Hero"));

    // Active party member via `SetValue`.
    assert!(t.set_value("GUI.SelectedChar 5"));
    assert_eq!(t.selected_char, Some(5));
    assert_eq!(t.get("GUI.SelectedChar").as_deref(), Some("5"));
    assert_eq!(t.get("GUI.SelectedChar.Name").as_deref(), Some("Alistair"));
    assert_eq!(t.get("GUI.SelectedChar.Equipment.0.ID").as_deref(), Some("102"));
    assert_eq!(
        t.get("GUI.SelectedChar.Equipment.0.Name").as_deref(),
        Some("Alistair Sword")
    );
    assert!(name_obs.update(t.walk("GUI.SelectedChar.Name"), 0.0));
    assert_eq!(name_obs.told(), Some("Alistair"));

    // Inactive pool member (outside `members`): immediately readable before any refresh.
    assert!(t.set_value("GUI.SelectedChar 8"));
    assert_eq!(t.selected_char, Some(8));
    assert_eq!(t.get("GUI.SelectedChar").as_deref(), Some("8"));
    assert_eq!(t.get("GUI.SelectedChar.Name").as_deref(), Some("Sten"));
    assert_eq!(t.get("GUI.SelectedChar.Equipment.0.ID").as_deref(), Some("103"));
    assert_eq!(t.item(103).map(|i| i.name.as_str()), Some("Sten Greatsword"));
    assert!(name_obs.update(t.walk("GUI.SelectedChar.Name"), 0.0));
    assert_eq!(name_obs.told(), Some("Sten"));

    // Switching to another inactive pool member via `SetValueUnicode` and normalized token path.
    assert!(t.set_value_unicode(".GUI..SelectedChar 9"));
    assert_eq!(t.get("GUI.SelectedChar.Name").as_deref(), Some("Wynne"));
    assert_eq!(t.get("GUI.SelectedChar.Equipment.0.ID").as_deref(), Some("104"));
    assert!(name_obs.update(t.walk("GUI.SelectedChar.Name"), 0.0));
    assert_eq!(name_obs.told(), Some("Wynne"));

    // Extraction failure leaves the current selection intact.
    for bad in [
        "GUI.SelectedChar NaN",
        "GUI.SelectedChar",
        "GUI.SelectedChar 99999999999999999999",
    ] {
        assert!(t.set_value(bad), "{bad}");
        assert_eq!(t.selected_char, Some(9), "{bad}");
        assert_eq!(t.get("GUI.SelectedChar.Name").as_deref(), Some("Wynne"), "{bad}");
    }
}

/// World-backed `SetValue` paths (`ClientOptions.*`, `Journal.*`, `WorldMap.*`, `ArmyControl.*`, `Player.*`,
/// `Party.*`) update both `Tree` and `World` synchronously without caching anything in `Tree::written` (issue #697).
#[test]
fn set_attribute_in_world_mutates_real_state_synchronously_without_written_shadowing() {
    use crate::gui::panels::army::{ArmySlot, ArmyView};
    use crate::gui::panels::fademap::FadeMapView;
    use crate::gui::tree::{CodexGroupView, CodexView, GroupView, PinView, QuestView};
    use crate::world::codex::{CodexEntry, CodexGroup};
    use crate::world::objects::plot_actions::ArmyInfo;
    use crate::world::plots::journal::{JournalEntry, PlotGroup};
    use crate::world::worldmap::maps::MapDef;
    use crate::world::worldmap::test_support::{map, pin};

    let mut w = World::default();
    w.plots_mut().journal.in_progress.push(JournalEntry {
        resref: "q_active".into(),
        updated: true,
        ..Default::default()
    });
    w.plots_mut().journal.completed.push(JournalEntry {
        resref: "q_done".into(),
        completed: true,
        updated: true,
        ..Default::default()
    });
    w.plots_mut().journal.groups.push(PlotGroup {
        resref: "grp_main".into(),
        name: u32::MAX,
        priority: 0,
        open_in_current: true,
        open_in_completed: false,
    });
    w.plots_mut().journal.codex.groups.push(CodexGroup {
        id: 1,
        updated: true,
        entries: vec![CodexEntry {
            resref: "cod_1".into(),
            name: u32::MAX,
            index: 1,
            locked: false,
            updated: true,
            descriptions: Vec::new(),
        }],
        ..Default::default()
    });
    w.plots_mut().journal.codex.updated = true;

    w.add_world_maps(vec![
        MapDef {
            name: "world_map.map".into(),
            ..map("wm_primary", vec![pin("redcliffe", "red_ar"), pin("denerim", "den_ar")])
        },
        MapDef {
            name: "fade_map.map".into(),
            ..map("wm_fade", vec![pin("raw", "raw_ar"), pin("sloth", "sloth_ar")])
        },
    ]);
    let primary_id = w.by_tag("wm_primary", 0).unwrap();
    w.set_world_map_primary(primary_id);
    let p0 = w.world_map().map(primary_id).unwrap().pins()[0];
    w.world_map_mut().set_pin_recently_activated(p0, true);

    w.plots_mut().actions.new_set = true;
    w.plots_mut().actions.table.push(ArmyInfo {
        id: 9,
        set: 2,
        state: 1,
        count: -1,
        updated: true,
        cooldown: None,
    });
    w.plots_mut().actions.shown = vec![Some(0)];

    let mut t = Tree::default();
    t.journal.plots.push(QuestView {
        resref: "q_active".into(),
        updated: true,
        ..Default::default()
    });
    t.journal.completed.push(QuestView {
        resref: "q_done".into(),
        completed: true,
        updated: true,
        ..Default::default()
    });
    t.journal.groups.push(GroupView {
        resref: "grp_main".into(),
        expanded_in_current: true,
        expanded_in_completed: false,
        ..Default::default()
    });
    t.journal.codex.push(CodexGroupView {
        group: 1,
        entries: vec![CodexView {
            resref: "cod_1".into(),
            updated: true,
            ..Default::default()
        }],
        ..Default::default()
    });
    t.worldmap.pins.push(PinView {
        tag: "redcliffe".into(),
        recently_activated: true,
        ..Default::default()
    });
    t.fademap = Some(FadeMapView {
        pins: vec![PinView::default(), PinView::default()],
        last_states: vec![0, 0],
        player_area: String::new(),
    });
    t.army = Some(ArmyView {
        action_set: 2,
        new_action_set: true,
        enabled: true,
        slots: vec![ArmySlot {
            id: 9,
            updated: true,
            ..Default::default()
        }],
    });

    // 1. ClientOptions.GameOptions.ShowTutorials (from popuplayer.gfx checkbox)
    assert!(t.set_attribute_in_world(Some(&mut w), "ClientOptions.GameOptions.ShowTutorials", "false"));
    assert_eq!(t.get("ClientOptions.GameOptions.ShowTutorials").as_deref(), Some("0"));
    assert!(!w.interface().tutorials.show);
    // Later Options Menu edits are never shadowed by `Tree::written`.
    t.options.set("GameOptions.ShowTutorials", "1");
    assert_eq!(t.get("ClientOptions.GameOptions.ShowTutorials").as_deref(), Some("1"));

    // 2. Journal quest Updated, PlotGroups Expanded, Codex Updated
    assert!(t.set_attribute_in_world(Some(&mut w), "Journal.PlotList.0.Updated", "false"));
    assert!(!w.plots().journal.in_progress[0].updated);
    assert_eq!(t.get("Journal.PlotList.0.Updated").as_deref(), Some("0"));
    assert!(t.set_attribute_in_world(Some(&mut w), "Journal.CompletedPlots.0.Updated", "0"));
    assert!(!w.plots().journal.completed[0].updated);
    assert!(t.set_attribute_in_world(Some(&mut w), "Journal.PlotGroups.0.ExpandedInCurrentQuests", "0"));
    assert!(t.set_attribute_in_world(Some(&mut w), "Journal.PlotGroups.0.ExpandedInCompletedQuests", "true"));
    assert!(!w.plots().journal.groups[0].open_in_current);
    assert!(w.plots().journal.groups[0].open_in_completed);
    assert!(t.set_attribute_in_world(Some(&mut w), "Journal.CodexGroups.0.CodexList.0.Updated", "false"));
    assert!(!w.plots().journal.codex.updated);
    assert!(!w.plots().journal.codex.groups[0].entries[0].updated);

    // 3. WorldMap LastClickedPinIndex, RecentlyActivated, FadeMap LastState
    assert!(t.set_attribute_in_world(Some(&mut w), "WorldMap.LastClickedPinIndex", "1"));
    assert_eq!(w.world_map().last_clicked_pin(), 1);
    assert_eq!(t.get("WorldMap.LastClickedPinIndex").as_deref(), Some("1"));
    // Extraction failure keeps previous pin index.
    assert!(t.set_attribute_in_world(Some(&mut w), "WorldMap.LastClickedPinIndex", "NaN"));
    assert_eq!(w.world_map().last_clicked_pin(), 1);

    assert!(t.set_attribute_in_world(Some(&mut w), "WorldMap.PrimaryMap.Locations.0.RecentlyActivated", "0"));
    assert!(!w.world_map().pin(p0).unwrap().recently_activated());
    assert!(t.set_attribute_in_world(Some(&mut w), "WorldMap.FadeMap.Locations.1.LastState", "3"));
    let (fade_id, _) = w.world_map().fade_map().unwrap();
    let f1 = w.world_map().map(fade_id).unwrap().pins()[1];
    assert_eq!(w.world_map().pin(f1).unwrap().last_state().0, 3);

    // 4. ArmyControl NewActionSet and Armies.<n>.Updated
    assert!(t.set_attribute_in_world(Some(&mut w), "ArmyControl.NewActionSet", "0"));
    assert!(t.set_attribute_in_world(Some(&mut w), "ArmyControl.Armies.0.Updated", "false"));
    assert!(!w.plots().actions.new_set);
    assert!(!w.plots().actions.table[0].updated);

    // 5. Player & Party attributes updated synchronously
    assert!(t.set_attribute_in_world(Some(&mut w), "Player.MapZoom", "2.5"));
    assert!(t.set_attribute_in_world(Some(&mut w), "Player.LegendVisible", "1"));
    assert!(t.set_attribute_in_world(Some(&mut w), "Party.HoldPositions", "true"));
    assert_eq!(w.interface().map_zoom, 2.5);
    assert!(w.interface().legend_visible);
    assert!(w.party_state().hold);
}
