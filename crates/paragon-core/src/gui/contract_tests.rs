//! The interface's contract, asked at its boundary: what a script, a player or a save observes of the scenes, the
//! full-screen stack, the messages that open and close screens, the token delivery queue, and which movies get the
//! pointer (the area page's part 5, properties 3 to 10).

use crate::gui::full_screen::{GuiModeFollow, Screen, Toggled};
use crate::gui::scenes;
use crate::gui::tree::{Hud, HudCall, IN_GAME, Invoke, Tree};
use crate::gui::{GameMode, Interface, Popup};
use crate::world::World;

/// A frame's host that asks nothing of the app: the switch alone.
struct NoHost;
impl crate::game_modes::game_mode_controller::FrameHost for NoHost {}

/// A world in `mode`, its request taken by the controller's update as the frame takes it.
fn world_in(mode: GameMode) -> World {
    let mut w = World::default();
    w.set_game_mode(GameMode::Explore, true);
    w.update_game_mode(&mut NoHost);
    if mode != GameMode::Explore {
        w.ask_mode(mode, true);
        w.update_game_mode(&mut NoHost);
    }
    w
}

/// A tree in the game with these scenes shown and pushed, in order, the closes they made taken.
fn in_game(stack: &[Screen]) -> Tree {
    let mut t = Tree {
        front_end: IN_GAME,
        ..Default::default()
    };
    for s in stack {
        t.full_screens.show_and_push(*s);
    }
    t.full_screens.take_closed();
    t
}

/// The ids `scenes_up` lists, plain.
fn ids_up(t: &Tree) -> Vec<i32> {
    t.scenes_up().into_iter().map(|(id, _)| id).collect()
}

/// Property 4 (0x0060AEB0): every scene shown by id is one the scripts are told of, with its id as the event's integer:
/// the HUD's seven in explore, the book's back with a book screen, the loading screen, character creation's; and 2
/// marks the inventory as a container's view. Nothing at the start menu, which has no module.
#[test]
fn every_scene_shown_by_id_is_told_with_its_id() {
    let mut t = in_game(&[]);
    t.game_mode = GameMode::Explore;
    let up = ids_up(&t);
    for id in scenes::HUD {
        assert!(up.contains(&id), "HUD scene {id:#x}");
    }
    t.bookback.back_up = true;
    t.loading_up = true;
    let up = ids_up(&t);
    assert!(up.contains(&scenes::BOOK_BACK));
    assert!(up.contains(&scenes::LOADING));
    t.container = Some(Default::default());
    t.full_screens.show_only(Screen::Inventory);
    assert!(t.scenes_up().contains(&(scenes::INVENTORY, true)));
    let creation = Tree {
        front_end: 1,
        ..Default::default()
    };
    assert!(ids_up(&creation).contains(&scenes::CHARGEN));
    let mut menu = Tree::default();
    menu.full_screens.show_and_push(Screen::Credits);
    assert!(menu.scenes_up().is_empty(), "the start menu: no module to tell");
}

/// Property 4: a scene shown is told once; a scene already shown is told nothing more (`ShowScene` refuses it); shown
/// again after a close, it is told again.
#[test]
fn a_scene_is_told_once_per_show() {
    let mut w = World::default();
    let mut f = crate::scripting::delivery::functions(&mut w);
    assert!(crate::gui::system::gui_opened(&mut f.game, Screen::Journal.id(), false));
    assert!(!crate::gui::system::gui_opened(
        &mut f.game,
        Screen::Journal.id(),
        false
    ));
    crate::gui::system::gui_closed(f.game.world, Screen::Journal.id());
    let mut f = crate::scripting::delivery::functions(&mut w);
    assert!(crate::gui::system::gui_opened(&mut f.game, Screen::Journal.id(), false));
}

/// Property 5 (0x00A55910, 0x00523FF0): a scene closed is not shown from the call on, and its movie is to be told
/// `FinishSceneFromGame` (the closes in the order made, the top first); a hidden HUD scene is kept, not closed.
#[test]
fn a_scene_closed_is_down_at_once_and_its_movie_finished() {
    let mut t = in_game(&[Screen::MainMenu, Screen::SaveLoad, Screen::Options]);
    t.full_screens.pop_all();
    assert!(!t.any_screen());
    for s in [Screen::MainMenu, Screen::SaveLoad, Screen::Options] {
        assert!(!t.up(s) && !t.screen_open(s.movie()), "{s:?}");
    }
    assert_eq!(
        t.full_screens.take_closed(),
        [Screen::Options, Screen::SaveLoad, Screen::MainMenu]
    );
    assert!(crate::gui::screens::hidden_not_closed("quickbar"));
    assert!(!crate::gui::screens::hidden_not_closed("conversation"));
}

/// Property 5: the outro scenes go by their Outro (Loading, Saving, FadeToBlackLoading), the others at once.
#[test]
fn the_outro_scenes_play_out_and_the_rest_close_at_once() {
    for s in &scenes::SCENES {
        let outro = matches!(s.id, scenes::LOADING | scenes::SAVING | 0x22);
        assert_eq!(s.behaviour.outro(), outro, "{}", s.name);
    }
}

/// Property 6 (0x0060B260, 0x00611740): a scene set full screen closes every scene up, top first, and is alone on the
/// stack; it is asked of the GUI mode, which the screens up ask for.
#[test]
fn set_full_screen_leaves_the_scene_alone_on_the_stack() {
    let mut t = in_game(&[Screen::MainMenu, Screen::SaveLoad]);
    let shown = t.handle_message_set_full_screen_gui_message("Journal", 1, GameMode::Gui);
    assert_eq!(shown, Some(Screen::Journal));
    assert_eq!(t.full_screens.ids(), [Screen::Journal]);
    assert_eq!(t.full_screens.take_closed(), [Screen::SaveLoad, Screen::MainMenu]);
    let mut w = world_in(GameMode::Explore);
    let mut follow = GuiModeFollow::default();
    t.follow_gui_mode(&mut w, &mut follow);
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Gui);
}

/// The follow tells the interface whether one of the twelve panels is up (what `OnGameModeChanged` 0x0060BC60 asks
/// of the screens) only where the answer differs: a frame with nothing new leaves the interface's change tick to the
/// host's systems that wait on it, and a panel shown is told in the frame it is shown.
#[test]
fn follow_gui_mode_tells_the_panels_answer_only_where_it_differs() {
    let mut w = world_in(GameMode::Explore);
    let mut t = in_game(&[]);
    let mut follow = GuiModeFollow::default();
    w.ecs_mut().clear_trackers();
    t.follow_gui_mode(&mut w, &mut follow);
    assert!(!w.interface().full_screen_panel);
    assert!(
        !w.ecs().is_resource_changed::<Interface>(),
        "no screen up and nothing asked: the interface is not written"
    );

    t.full_screens.show_and_push(Screen::Inventory);
    w.ecs_mut().clear_trackers();
    t.follow_gui_mode(&mut w, &mut follow);
    assert!(w.interface().full_screen_panel);
    assert!(w.ecs().is_resource_changed::<Interface>());
}

/// Property 6: the world map is refused at its GUI status 0, nothing changed; a name that is no scene pops every
/// screen.
#[test]
fn set_full_screen_refuses_the_world_map_at_status_0_and_pops_all_for_no_scene() {
    let mut t = in_game(&[Screen::Journal]);
    assert_eq!(
        t.handle_message_set_full_screen_gui_message("WorldMap", 0, GameMode::Gui),
        None
    );
    assert_eq!(t.full_screens.ids(), [Screen::Journal]);
    assert_eq!(
        t.handle_message_set_full_screen_gui_message("NoSuch", 0, GameMode::Gui),
        None
    );
    assert!(!t.any_screen());
}

/// Property 6: under a conversation or a cutscene the scene asked waits for the mode's end, the last asked wins.
#[test]
fn set_full_screen_under_a_conversation_waits_for_its_end() {
    let mut t = in_game(&[]);
    for mode in [GameMode::Dialog, GameMode::Cutscene] {
        assert_eq!(t.handle_message_set_full_screen_gui_message("Journal", 1, mode), None);
        assert_eq!(t.handle_message_set_full_screen_gui_message("Map", 1, mode), None);
        assert!(!t.any_screen());
        assert_eq!(t.full_screens.take_waiting(), Some(Screen::Map), "{mode:?}");
    }
}

/// Property 6 (0x0060F2A0, 0x0060B2E0): the toggle of the scene on top hides every screen and finishes the GUI mode; of
/// another, the set; of a name that is no scene, not handled.
#[test]
fn toggle_of_the_top_hides_all_and_ends_the_gui_mode() {
    let mut w = world_in(GameMode::Gui);
    let mut t = in_game(&[Screen::Inventory]);
    assert_eq!(
        t.handle_message_toggle_full_screen_gui_message(&mut w, "Journal", 1),
        Toggled::Shown(Screen::Journal)
    );
    assert!(!w.mode_finished());
    assert_eq!(
        t.handle_message_toggle_full_screen_gui_message(&mut w, "Journal", 1),
        Toggled::Hidden
    );
    assert!(!t.any_screen());
    assert!(w.mode_finished());
    assert_eq!(
        t.handle_message_toggle_full_screen_gui_message(&mut w, "NoSuch", 1),
        Toggled::NotHandled
    );
}

/// Property 6 (0x00610D20, 0x00610CE0): a push leaves the scenes under it up and asks no mode; a scene pushed while up
/// is on the stack twice, closed by the first pop.
#[test]
fn push_keeps_the_scenes_under_it_and_a_second_push_stacks_twice() {
    let mut w = world_in(GameMode::Gui);
    let mut t = in_game(&[Screen::MainMenu]);
    assert!(t.handle_message_push_gui_screen_message("SaveLoad"));
    assert!(t.up(Screen::MainMenu) && t.up(Screen::SaveLoad));
    assert!(!t.handle_message_push_gui_screen_message("NoSuch"));
    assert!(t.handle_message_push_gui_screen_message("SaveLoad"));
    assert_eq!(
        t.full_screens.ids(),
        [Screen::MainMenu, Screen::SaveLoad, Screen::SaveLoad]
    );
    t.handle_message_pop_gui_screen_message(&mut w);
    assert!(!t.up(Screen::SaveLoad));
    t.handle_message_pop_gui_screen_message(&mut w);
    assert_eq!(t.top(), Screen::MainMenu);
    assert!(t.up(Screen::MainMenu));
    assert!(!w.mode_finished());
}

/// Property 6 (0x0060F270, 0x0060FAF0): the pop or the hide by name that empties the stack finishes the GUI mode; one
/// that leaves a scene keeps it; a hide by a name that is no scene does nothing.
#[test]
fn emptying_the_stack_by_pop_or_hide_ends_the_gui_mode() {
    let mut w = world_in(GameMode::Gui);
    let mut t = in_game(&[Screen::MainMenu, Screen::SaveLoad, Screen::Options]);
    t.handle_message_hide_gui_screen_message(&mut w, "SaveLoad");
    assert_eq!(t.full_screens.ids(), [Screen::MainMenu, Screen::Options]);
    t.handle_message_hide_gui_screen_message(&mut w, "NoSuch");
    assert_eq!(t.full_screens.ids().len(), 2);
    t.handle_message_pop_gui_screen_message(&mut w);
    assert!(!w.mode_finished());
    t.handle_message_hide_gui_screen_message(&mut w, "MainMenu");
    assert!(!t.any_screen());
    assert!(w.mode_finished());

    let mut w = world_in(GameMode::Gui);
    let mut t = in_game(&[Screen::Inventory]);
    t.handle_message_pop_gui_screen_message(&mut w);
    assert!(w.mode_finished());
}

/// Property 6 (0x006117B0, 0x00611890, 0x00613B40): Tab cycles only a lone ring scene, wrapping both ways, and shows
/// the neighbour alone; the ring is 0, 8, 9, 0xF, 0x11, 0x14; the last ring scene shown starts at the inventory.
#[test]
fn tab_cycles_only_a_lone_ring_scene() {
    let cases = [
        (Screen::CharacterRecord, true, Some(Screen::Inventory)),
        (Screen::MainMenu, true, Some(Screen::CharacterRecord)),
        (Screen::CharacterRecord, false, Some(Screen::MainMenu)),
        (Screen::Map, false, Some(Screen::Journal)),
        (Screen::Skills, true, None),
        (Screen::Store, false, None),
    ];
    for (from, right, next) in cases {
        let mut t = in_game(&[from]);
        assert_eq!(
            t.handle_message_cycle_full_screen_gui_message(right),
            next,
            "{from:?} {right}"
        );
        if let Some(next) = next {
            assert_eq!(t.full_screens.ids(), [next]);
        }
    }
    let mut t = in_game(&[Screen::MainMenu, Screen::Options]);
    assert_eq!(
        t.handle_message_cycle_full_screen_gui_message(true),
        None,
        "two scenes up"
    );
    let ids: Vec<i32> = crate::gui::full_screen::CYCLE.iter().map(|s| s.id()).collect();
    assert_eq!(ids, [0, 8, 9, 0xF, 0x11, 0x14]);
    let mut t = in_game(&[]);
    assert_eq!(
        t.handle_message_display_last_full_screen_gui_message(),
        Screen::Inventory
    );
    let mut t = in_game(&[Screen::Journal, Screen::Store]);
    assert_eq!(t.handle_message_display_last_full_screen_gui_message(), Screen::Journal);
}

/// Property 7 (0x0060BC60): the HUD's seven shown in explore and combat, five kept over a panel or a box in the GUI
/// mode and in a save's load, all hidden in the GUI mode otherwise, closed in any other mode.
#[test]
fn the_hud_follows_the_mode_change() {
    let mut ui = Interface::default();
    for (mode, panel, popup, kind, hud, closed) in [
        (GameMode::Explore, false, false, 0, Hud::Up, false),
        (GameMode::Combat, false, false, 0, Hud::Up, false),
        (GameMode::Gui, true, false, 0, Hud::Panel, false),
        (GameMode::Gui, false, true, 0, Hud::Panel, false),
        (GameMode::Gui, false, false, 0, Hud::Down, false),
        (GameMode::Loading, false, false, 2, Hud::Down, true),
        (GameMode::Dialog, false, false, 0, Hud::Down, true),
    ] {
        ui.full_screen_panel = panel;
        ui.popup_up = popup;
        ui.loading_kind = kind;
        ui.on_game_mode_changed(mode);
        assert_eq!(
            (ui.hud, ui.hud_closed),
            (hud, closed),
            "{mode:?} panel {panel} popup {popup}"
        );
    }
}

/// Property 7 (0x00606720): the interface key hides the seven and keeps them, the next shows them again.
#[test]
fn the_interface_key_hides_and_shows_the_huds_seven() {
    let mut t = in_game(&[]);
    t.game_mode = GameMode::Explore;
    assert_eq!(t.toggle_main_interface(), HudCall::Hide);
    for id in scenes::HUD {
        let movie = scenes::by_id(id).unwrap().movie;
        assert!(!t.screen_open(movie), "{movie}");
        assert!(crate::gui::screens::hidden_not_closed(movie), "{movie} is kept");
    }
    assert_eq!(t.toggle_main_interface(), HudCall::Show);
    assert!(t.screen_open("quickbar"));
}

/// Property 8 (0x00606BD0): a box asked while one is pending or up is refused, not queued.
#[test]
fn a_box_over_a_box_is_refused() {
    let text = |_: u32| Some("text".to_owned());
    let boxed = |message| Popup {
        message,
        kind: 0,
        owner: 0,
        input: false,
        default_input: 0,
        notice: None,
        argument: None,
    };
    let mut ui = Interface::default();
    assert!(ui.show_popup(boxed(1), 1, text));
    assert!(
        !ui.show_popup(boxed(2), 1, text),
        "the second behind the first: refused"
    );
    assert_eq!(ui.popup_pending, Some(boxed(1)));
    let mut ui = Interface {
        popup_up: true,
        ..Interface::default()
    };
    assert!(!ui.show_popup(boxed(3), 1, text), "one is up");
    assert_eq!(ui.popup_pending, None);
}

/// Property 8 (0x0060BA80, 0x0060FB50): a box shown in explore puts the popup layer alone on the stack in the GUI mode;
/// its close takes the layer off with no close of its scene and ends the mode when nothing else is stacked.
#[test]
fn a_box_in_explore_runs_the_gui_mode_until_it_closes() {
    let mut w = world_in(GameMode::Explore);
    let mut t = in_game(&[]);
    w.interface_mut().popup_pending = Some(Popup {
        message: 7,
        kind: 0,
        owner: 0,
        input: false,
        default_input: 0,
        notice: None,
        argument: None,
    });
    let shown = w.interface_mut().show_pending_dialog_box(GameMode::Explore).unwrap();
    assert!(shown.switch_to_gui && w.interface().popup_up);
    t.popup = true;
    t.show_popup_layer_alone();
    let mut follow = GuiModeFollow::default();
    t.follow_gui_mode(&mut w, &mut follow);
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Gui);
    assert_eq!(t.full_screens.ids(), [Screen::PopupLayer]);
    t.handle_message_dialog_box_closed_message(&mut w);
    assert!(!t.popup && !w.interface().popup_up && !t.any_screen());
    assert!(
        t.full_screens.take_closed().is_empty(),
        "the layer is taken off, not closed"
    );
    assert!(w.mode_finished());
}

/// The popup layer's one call for a box, `PopupLayer.ShowDialogBoxFromGame` (0x0060BBAA).
fn show_dialog_box_from_game() -> Invoke {
    Invoke::new("popuplayer", "PopupLayer", "ShowDialogBoxFromGame")
}

/// Property 8 (0x0060BB60, 0x0060FB50): a movie's own box (`GUI.ShowDialogBox`) at the start menu, in character
/// creation and in the game, the popup layer down (a pop closed it): its scene is shown, not pushed, its movie is up
/// and told to show the box (the box holds the input by its own context, not by `popup`), and no mode is asked for. The
/// box's close leaves the scene up and the mode as it was.
#[test]
fn a_movies_box_shows_the_popup_layer_in_every_front_end() {
    for (front_end, mode) in [
        (crate::gui::screens::START_MENU, GameMode::Pregame),
        (crate::gui::screens::CREATION, GameMode::CharGen),
        (IN_GAME, GameMode::Explore),
    ] {
        let mut w = world_in(mode);
        let mut t = Tree {
            front_end,
            ..Default::default()
        };
        assert!(!t.screen_open("popuplayer"), "{mode:?}: down before");
        assert!(t.handle_message_show_dialog_box_message(), "{mode:?}: handled");
        assert!(
            t.up(Screen::PopupLayer) && t.screen_open("popuplayer"),
            "{mode:?}: shown"
        );
        assert!(!t.popup, "{mode:?}: the movie's box holds the input itself");
        assert!(!t.any_screen(), "{mode:?}: not pushed");
        assert_eq!(t.invokes, [show_dialog_box_from_game()], "{mode:?}");
        assert!(
            !w.interface().popup_up,
            "{mode:?}: the box byte is ShowPendingDialogBox's alone"
        );
        t.handle_message_dialog_box_closed_message(&mut w);
        assert!(!t.popup, "{mode:?}: the box is down");
        assert!(t.screen_open("popuplayer"), "{mode:?}: the scene stays up");
        assert!(t.full_screens.take_closed().is_empty(), "{mode:?}: nothing closed");
        w.tick(0.0);
        assert_eq!(w.game_mode_controller().mode(), mode, "{mode:?}: the mode as it was");
    }
}

/// Property 8 (0x005DB7F0, 0x0060BB60): the popup layer's scene is up from the start in every front end
/// (`CClientExoApp::Initialize` shows it, 0x005DC165) and on no stack, so it asks for no GUI mode and no scene is told
/// to scripts; a box then shows nothing again (the shown byte tested at 0x0060BB73) and only tells the movie.
#[test]
fn the_popup_layer_is_up_from_the_start_and_asks_for_no_mode() {
    for front_end in [crate::gui::screens::START_MENU, crate::gui::screens::CREATION, IN_GAME] {
        let mut t = Tree {
            front_end,
            ..Default::default()
        };
        t.client_initialize_scenes();
        assert!(t.screen_open("popuplayer") && !t.any_screen(), "front end {front_end}");
        assert!(!t.popup, "front end {front_end}: no box");
        assert!(!ids_up(&t).contains(&Screen::PopupLayer.id()), "front end {front_end}");
        assert!(t.handle_message_show_dialog_box_message());
        assert_eq!(t.invokes, [show_dialog_box_from_game()]);
        assert!(t.full_screens.take_closed().is_empty());
    }
    let mut w = world_in(GameMode::Explore);
    let mut t = in_game(&[]);
    t.client_initialize_scenes();
    let mut follow = GuiModeFollow::default();
    t.follow_gui_mode(&mut w, &mut follow);
    w.tick(0.0);
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::Explore,
        "no GUI mode for the layer up"
    );
}

/// Property 8 (0x0060F240, 0x0060BB60): the popup layer on the stack (a box shown in explore) is closed by a pop of
/// every screen like any other, its movie told; the next box shows it again.
#[test]
fn a_popup_layer_popped_is_shown_again_by_the_next_box() {
    let mut t = in_game(&[]);
    t.client_initialize_scenes();
    t.show_popup_layer_alone();
    t.pop_full_screens();
    assert!(!t.screen_open("popuplayer"));
    assert_eq!(t.full_screens.take_closed(), [Screen::PopupLayer]);
    assert!(t.handle_message_show_dialog_box_message());
    assert!(t.screen_open("popuplayer") && !t.popup && !t.any_screen());
}

/// Property 9 (0x0060ED40): `InvokeCallbackMessage movie function argument` calls the function in that movie with one
/// trimmed string.
#[test]
fn invoke_callback_calls_the_function_with_one_trimmed_string() {
    let call =
        Invoke::invoke_callback("Portraits SharedLibrary.Portrait.DisplayPortraitMessage   hello there  ").unwrap();
    assert_eq!(call.movie, "portraits");
    assert_eq!(
        (call.object.as_str(), call.method.as_str()),
        ("SharedLibrary.Portrait", "DisplayPortraitMessage")
    );
    assert_eq!(call.argument.as_deref(), Some("hello there"));
}

/// Property 10 (0x0060C830, 0x0060C890): `SetSelectedChar` makes the creature the screens' and has its quickbar
/// rebuilt; the GUI mode's enter selects the follower a message left, once, else the controlled creature.
#[test]
fn the_selected_character_is_set_and_its_quickbar_rebuilt() {
    let mut t = in_game(&[]);
    t.set_selected_char(Some(5));
    assert_eq!(t.selected_char, Some(5));
    assert_eq!(t.selected_asks, [5]);
    t.gui_follower = Some(4);
    t.select_default_character(None);
    assert_eq!(t.selected_char, Some(4));
    t.select_default_character(None);
    assert_eq!(t.selected_char, None, "the follower is taken once");
}

/// Property 7 (0x00606DB0): what keeps part of the HUD in the GUI mode is one of the twelve panels shown, whether it is
/// the stack's base or pushed over another, and the loot panel (the inventory's scene in its container view); the menus
/// keep none.
#[test]
fn a_panel_shown_anywhere_on_the_stack_or_the_loot_panel_keeps_the_hud() {
    assert!(!in_game(&[]).is_full_screen_panel_shown());
    assert!(!in_game(&[Screen::MainMenu, Screen::Options]).is_full_screen_panel_shown());
    assert!(in_game(&[Screen::MainMenu, Screen::Journal]).is_full_screen_panel_shown());
    let mut t = in_game(&[Screen::Inventory]);
    t.container = Some(Default::default());
    assert!(t.is_full_screen_panel_shown());
}

/// Property 6 (0x0060C670, 0x0060C530): a script's OpenInventory sets the inventory full screen as the container's
/// view: alone on the stack, the GUI mode asked for it, the scene told with the container's integer, the movie's own
/// `ShowContainer` write of its last close given way; another screen set full screen pops it.
#[test]
fn a_container_opens_the_inventory_alone_on_the_stack() {
    use crate::gui::panels::openers::ScreenAsk;
    let mut w = world_in(GameMode::Explore);
    let mut t = in_game(&[]);
    t.written.insert("GUIInventory.ShowContainer".into(), "0".into());
    assert_eq!(
        t.handle_screen_ask(&mut w, ScreenAsk::Container),
        Some(Screen::Inventory)
    );
    assert_eq!(t.full_screens.ids(), [Screen::Inventory]);
    t.container = Some(Default::default());
    assert_eq!(t.get("GUIInventory.ShowContainer").as_deref(), Some("1"));
    assert!(t.scenes_up().contains(&(scenes::INVENTORY, true)));
    assert!(t.screen_open("inventory"));
    let mut follow = GuiModeFollow::default();
    t.follow_gui_mode(&mut w, &mut follow);
    w.update_game_mode(&mut NoHost);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Gui);
    t.handle_message_set_full_screen_gui_message("Journal", 1, GameMode::Gui);
    assert!(!t.up(Screen::Inventory));
    assert!(!t.screen_open("inventory"));
}

/// Property 3 (0x00519AA0, 0x00519B00): the values pending for a movie arrive as ids and strings in the order first
/// queued, a later value for an id replacing it where it stands; what the callbacks queue comes in the next round, at
/// most eleven rounds a delivery, and the rest is dropped.
#[test]
fn pending_values_arrive_in_order_in_rounds_of_what_the_callbacks_queue() {
    use crate::gui::tokens::{Pending, ROUNDS, deliver_tokens};

    let mut pending = Pending::default();
    pending.queue_token_value(7, "a".into());
    pending.queue_token_value(3, "b".into());
    pending.queue_token_value(7, "c".into());
    let mut rounds: Vec<(Vec<i64>, Vec<String>)> = Vec::new();
    let delivered = deliver_tokens(&mut pending, |ids, values, queue| {
        rounds.push((ids.to_vec(), values.to_vec()));
        // Every callback queues one more value under a new id.
        queue.queue_token_value(100 + rounds.len() as i64, "more".into());
    });
    assert_eq!(rounds[0], (vec![7, 3], vec!["c".to_owned(), "b".to_owned()]));
    assert_eq!(rounds[1], (vec![101], vec!["more".to_owned()]));
    assert_eq!(rounds.len(), ROUNDS, "at most eleven rounds");
    assert_eq!(ROUNDS, 11);
    assert_eq!(delivered, 2 + ROUNDS - 1);
    assert!(pending.is_empty(), "what is left after the last round is dropped");
}

/// Property 10 (0x00515680): the movies under the pointer get the move from the top layer down, enabled until a modal
/// one has been passed and disabled below it; `MouseOverInterface` (0x00511420) is true while one is under the pointer.
#[test]
fn the_movies_under_a_modal_one_get_the_mouse_disabled() {
    use crate::gui::pointer::{self, MovieInfo, Pointer, STATE_SHOWN};

    let mut p = Pointer::default();
    let infos = [
        MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        },
        MovieInfo {
            flags: pointer::FLAG_MODAL,
            state: STATE_SHOWN,
        },
        MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        },
    ];
    let calls = p.send_mouse_moves((10, 10), vec![0, 1, 2], &infos, [false; 3]);
    let enabled: Vec<(usize, bool)> = calls
        .iter()
        .filter_map(|c| match c {
            pointer::Call::Move { movie, to } => Some((*movie, *to != pointer::OFF_SCREEN)),
            _ => None,
        })
        .collect();
    assert_eq!(enabled, [(2, true), (1, true), (0, false)]);
    assert!(p.over_interface(true));
}
