use crate::gui::GameMode;
use crate::save::ask::saving_enabled;
use crate::world::World;

/// `GameModeController::SetGameMode` 0x006414A0 at 0x006416C4: a base mode whose no-saving byte is set (combat,
/// dead) turns saving off when it is asked for, even while it only waits behind a full-screen screen (which leaves
/// the flag alone).
#[test]
fn set_game_mode_turns_saving_off_at_the_request_of_a_no_saving_base_mode() {
    let (mut w, _) = crate::test_support::world();
    w.ask_and_take(GameMode::Explore, true);
    w.enter_gui_mode(false);
    assert!(saving_enabled(&w), "the screen leaves the flag on");
    w.set_game_mode(GameMode::Combat, false);
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::Gui,
        "the request waits under the screen"
    );
    assert!(!saving_enabled(&w), "saving went off with the request");
}

/// TakeRequest (0x00640C60) gates the queue and base slot on the current mode's slots 10 to 12.
/// Dialog, Movie and Cutscene use the false stub 0x005C5E80 for slots 10 and 12.
#[test]
fn take_request_gate_uses_the_current_mode_and_the_queue() {
    use GameMode::*;
    for (mode, finished, interruptible, waiting, taken) in [
        (Invalid, false, false, false, true),
        (Explore, false, false, false, true),
        (Combat, false, false, false, true),
        (Cutscene, true, false, false, true),
        (Cutscene, false, false, true, false),
        (Cutscene, true, false, true, true),
        (Dialog, false, false, true, false),
        (Dialog, true, false, true, true),
        (Movie, false, false, true, false),
        (Movie, true, false, true, true),
        (Gui, false, true, true, true),
        (Gui, false, true, false, false),
        (Gui, true, false, false, true),
    ] {
        assert_eq!(
            mode.take_request(finished, interruptible, waiting),
            taken,
            "{mode:?}, finished={finished}, interruptible={interruptible}, waiting={waiting}"
        );
    }
}

/// `set_game_mode_files_and_the_update_takes`: 0x006414A0 files a base request and switches nothing; the update's
/// take (0x00640C60) acts on it at the next tick, 0x00641EB7 zeroing the slot's force once taken.
#[test]
fn set_game_mode_files_and_the_update_takes() {
    let mut world = World::default();
    world.set_game_mode(GameMode::Combat, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
    assert!(!world.game_mode_controller().base_request_force());
    // An unforced request for the current mode is dropped, a forced one is taken (0x00640D3E, 0x00640D45).
    world.set_game_mode(GameMode::Combat, false);
    world.tick(2.0);
    assert!(world.next_given_to().is_some(), "the first switch's event");
    assert!(world.next_given_to().is_none());
    world.set_game_mode(GameMode::Combat, true);
    world.tick(3.0);
    assert!(world.next_given_to().is_some());
}

/// `take_request_waits_under_a_mode_that_takes_none`: 0x00640CAE and 0x00640CC1, a request made under a cutscene
/// waits across updates, and is taken when the cutscene finishes; under a screen (interruptible) a stack request is
/// taken at once.
#[test]
fn take_request_waits_under_a_mode_that_takes_none() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Cutscene, true);
    world.set_game_mode(GameMode::Movie, false);
    world.tick(1.0);
    world.tick(2.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert_eq!(world.game_mode_controller().requests().len(), 1);
    world.leave_cutscene();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);

    let mut world = World::default();
    world.enter_gui_mode(false);
    world.set_game_mode(GameMode::Combat, false);
    world.tick(1.0);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Gui,
        "a base request waits for the screen to close"
    );
    world.set_game_mode(GameMode::Movie, false);
    world.tick(2.0);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Movie,
        "a stack request interrupts the screen"
    );
}

/// `ShowPartyPickerMessage`'s handler 0x007183A0 files `SetGameMode(12, 0, 0)` (CALL 0x007183B1): filed, nothing
/// switched; the controller's update takes it (CALL 0x00641F9A) from a base mode and from a screen, the screen's
/// mode left first, and under a conversation it waits until the conversation ends (0x00640CAE). The take is
/// `TakeRequest` 0x00640C60, whose gate (0x00640C84, 0x00640CC1) asks the current mode: a base mode takes it; a
/// cutscene (`IsFinished` 0x006922D0), a movie (0x006DC3A0) and the loading mode (0x006C51E0, 0x006C58C0) answer
/// from their state; a screen is interruptible while open (0x00718740) and finished (0x00718730) once closed;
/// character creation's slots (0x00719260, 0x00719250) are the host's.
#[test]
fn set_game_mode_0x006414a0_files_the_picker_and_the_update_takes_it() {
    let mut world = World::default();
    world.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Explore,
        "filed, not switched"
    );
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);

    let mut world = World::default();
    world.ask_and_take(GameMode::Dialog, true);
    world.set_game_mode(GameMode::PartyPicker, false);
    world.tick(1.0);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Dialog,
        "a conversation takes no request"
    );

    // The start menu is interruptible (GameModePregame vftable 0x00B06CE4, slot 12 +0x30 = 0x004137C0, `MOV AL,1;
    // RET`).
    let mut world = World::default();
    world.ask_and_take(GameMode::Pregame, true);
    world.set_game_mode(GameMode::PartyPicker, false);
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
}

/// `GameModePartyPicker::IsFinished` 0x0076AAB0 (`MOV AL, [ECX + 0x98]`, slot 11) answers false while +0x98 is
/// clear, as the mode is entered; its slots 10 and 12 are the false stub, so a request filed while the picker is up
/// (a script's SetGameMode, 0x0065E511) waits and the mode stays the picker (`TakeRequest` 0x00640C60).
#[test]
fn party_picker_is_finished_0x0076aab0_clear_byte_holds_requests() {
    let mut world = World::default();
    world.set_game_mode(GameMode::PartyPicker, false);
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
    assert!(
        !world.interface().picker_finished,
        "the mode is entered with +0x98 clear"
    );
    assert!(!world.takes_request_now(), "nothing waits yet");
    world.set_game_mode(GameMode::Gui, false);
    assert!(!world.takes_request_now(), "+0x98 clear: IsFinished false");
    world.tick(2.0);
    world.tick(3.0);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::PartyPicker,
        "the take waits"
    );
    assert!(!world.takes_request_now(), "the request still waits");
}

/// With the GUI open (0x00718730, 0x00718740), TakeRequest (0x00640C60) only takes
/// queued requests. A request for Combat waits in the base slot until the screen closes.
#[test]
fn an_open_screen_holds_a_base_request_until_it_closes() {
    let mut world = World::default();
    world.enter_gui_mode(false);
    assert!(!world.takes_request_now());
    world.set_game_mode(GameMode::Combat, false);
    assert!(world.game_mode_controller().requests().is_empty());
    assert!(!world.takes_request_now());
    assert!(!world.takes_base_request_now());
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
    world.tick(2.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
    assert_eq!(world.game_mode_controller().base_request_mode(), GameMode::Combat);
    world.leave_gui_mode();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Gui);
}

/// `GameModeGUI::IsInterruptible` 0x00718740 (`NEG AL; SBB EAX,EAX; ADD EAX,1` on the byte +0x84+0xC) answers true
/// while the screen is open, so with a request on the stack the take's gate opens (0x00640CAE): the request filed
/// under the screen is taken at the next update, the screen's mode the one left.
#[test]
fn gui_is_interruptible_0x00718740_open_screen_takes_a_stack_request() {
    let mut world = World::default();
    world.enter_gui_mode(false);
    world.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Gui,
        "filed, not switched"
    );
    assert!(world.takes_request_now(), "open and a request waiting: the gate opens");
    assert_eq!(world.game_mode_controller().requests().len(), 1);
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Gui);
}

/// Once the closing step has set +0x98 (`GameModePartyPicker::Update` 0x0076C720), `IsFinished` 0x0076AAB0 answers
/// true and the controller's take (0x00640C60) leaves the picker: a waiting stack request is taken before the base
/// slot, and with nothing on the stack the base slot's standing explore is taken back.
#[test]
fn party_picker_is_finished_0x0076aab0_set_byte_takes_the_stack_then_the_base() {
    let mut world = World::default();
    world.set_game_mode(GameMode::PartyPicker, false);
    world.tick(1.0);
    world.set_game_mode(GameMode::Gui, false);
    world.tick(2.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
    world.finish_party_picker();
    assert!(world.interface().picker_finished);
    assert!(world.takes_request_now(), "+0x98 set: IsFinished true");
    world.tick(3.0);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Gui,
        "the stack's request is taken before the base slot's explore"
    );

    let mut world = World::default();
    world.set_game_mode(GameMode::PartyPicker, false);
    world.tick(1.0);
    world.finish_party_picker();
    world.tick(2.0);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Explore,
        "an empty stack falls back to the base slot"
    );
}

/// `GameModeMovie::Finish` 0x006DC040 clears +0x84 (0x006DC0F9) before `ReturnToStartMenu(0)` files GM_PREGAME
/// (0x005DD51F): a movie playing (+0x84 set by `ForScript_PlayMovie`, 0x006DC713) takes no request; once finished,
/// the controller's update takes it straight, with no stop at the standing base mode between (one event 60, Movie
/// to Pregame).
#[test]
fn movie_finish_clears_the_byte_then_the_update_takes_the_start_menu() {
    let mut world = World::default();
    world.play_movie("");
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
    world.return_to_start_menu(false);
    world.tick(world.clock().now);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Movie,
        "+0x84 still set: IsFinished 0x006DC3A0 false"
    );
    // The start-up list's Finish: +0x84 cleared (0x006DC0F9), then `ReturnToStartMenu(0)` (0x006DC111).
    world.interface_mut().movie.return_to_start_menu = true;
    world.finish_movie();
    world.tick(world.clock().now);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    let mut told = Vec::new();
    while let Some((_, q)) = world.next_given_to() {
        told.push(q.event.data.ints().to_vec());
    }
    assert_eq!(
        told.last(),
        Some(&vec![GameMode::Pregame as i32, GameMode::Movie as i32])
    );
}
