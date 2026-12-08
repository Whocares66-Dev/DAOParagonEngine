use crate::gui::GameMode;
use crate::save::ask::saving_enabled;
use crate::world::World;

/// `switch_mode_clears_the_stack_for_the_pregame_mode`: 0x00641EA7, the mode 8 test, then `ClearRequests`: the
/// requests behind the one taken are dropped at the switch.
#[test]
fn switch_mode_clears_the_stack_for_the_pregame_mode() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Cutscene, true);
    world.ask_and_take(GameMode::Pregame, false);
    world.ask_and_take(GameMode::Movie, false);
    assert_eq!(world.game_mode_controller().requests().len(), 2);
    world.leave_cutscene();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert!(world.game_mode_controller().requests().is_empty());
}

/// `switch_mode_clears_the_stack_for_a_load_but_kind_3`: 0x00641EA0, the loading mode's kind 3 skips
/// `ClearRequests`, any other kind clears.
#[test]
fn switch_mode_clears_the_stack_for_a_load_but_kind_3() {
    for (kind, kept) in [(3, 1), (7, 0)] {
        let mut world = World::default();
        world.ask_and_take(GameMode::Cutscene, true);
        if kind == 3 {
            world.ask_save(crate::save::ask::SaveAsked {
                kind: crate::save::ask::SaveKind::PostCampaign,
                slot: 1,
                description: String::new(),
            });
        } else {
            world.ask_area_transition("a", "w", crate::scripting::value::OBJECT_INVALID);
        }
        world.ask_and_take(GameMode::Movie, false);
        world.leave_cutscene();
        assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
        assert_eq!(world.game_mode_controller().requests().len(), kept, "kind {kind}");
    }
}

/// `switch_mode_takes_a_second_request_after_the_leave`: 0x00641DE9, a base-slot request with a request put on the
/// stack by the old mode's leave is replaced by it (0x00641DF0 not taken).
#[test]
fn switch_mode_takes_a_second_request_after_the_leave() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Dialog, true);
    world.ask_and_take(GameMode::Explore, false);
    assert!(world.game_mode_controller().requests().is_empty());
    world.leave_dialogue_with(|w| w.ask_mode(GameMode::Movie, false));
    assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
}

/// `GameModeController::SetGameMode` 0x006414A0 at 0x006416C4: a base mode whose no-saving byte is set (combat,
/// dead) turns saving off when it is asked for, even while it only waits behind a full-screen screen (which leaves
/// the flag alone).
#[test]
fn set_game_mode_turns_saving_off_at_the_request_of_a_no_saving_base_mode() {
    let (mut w, _) = crate::test_support::world();
    w.ask_and_take(GameMode::Explore, true);
    w.enter_gui_mode(false);
    assert!(saving_enabled(&w), "the screen leaves the flag on");
    w.ask_and_take(GameMode::Combat, false);
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::Gui,
        "the request waits under the screen"
    );
    assert!(!saving_enabled(&w), "saving went off with the request");
}

/// `take_request_gate_waits_under_a_mode_that_takes_none`: 0x00640CAE and 0x00640CC1, a request is taken with no
/// mode, under a base mode, under a finished mode, and under an interruptible mode only with the stack not empty.
#[test]
fn take_request_gate_waits_under_a_mode_that_takes_none() {
    assert!(GameMode::Invalid.take_request(false, false, false));
    assert!(GameMode::Explore.take_request(false, false, false));
    assert!(GameMode::Combat.take_request(false, false, false));
    assert!(GameMode::Cutscene.take_request(true, false, false));
    assert!(!GameMode::Cutscene.take_request(false, false, true));
    assert!(!GameMode::Dialog.take_request(false, false, true));
    assert!(GameMode::Gui.take_request(false, true, true));
    assert!(!GameMode::Gui.take_request(false, true, false));
    assert!(GameMode::Gui.take_request(true, false, false));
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
    world.enter_gui_mode(false);
    world.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Gui);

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

/// `GameModeGUI::IsFinished` 0x00718730 (`ADD ECX, 0x84`, then `MOV AL, [ECX + 0xC]` at 0x00838210) answers false
/// while the screen is open: the screen mode is no base mode and, with nothing on the stack, its interruptible slot
/// (0x00718740) opens nothing, so a base request is filed in the base slot and waits there across the controller's
/// updates. It is a byte load with no store (0x00838210): asking twice answers the same and leaves the mode and the
/// base slot as they were.
#[test]
fn gui_is_finished_0x00718730_open_screen_holds_a_base_request() {
    let mut world = World::default();
    world.enter_gui_mode(false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
    world.set_game_mode(GameMode::Combat, false);
    assert!(!world.takes_base_request_now(), "open: IsFinished false");
    assert!(
        !world.takes_base_request_now(),
        "a byte load with no store (0x00838210): asking again changes nothing"
    );
    world.tick(1.0);
    world.tick(2.0);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Gui,
        "the base request waits"
    );
    assert_eq!(
        world.game_mode_controller().base_request_mode(),
        GameMode::Combat,
        "filed in the base slot"
    );
}

/// Once the screen closes (the byte set at 0x00717BA0, so `IsFinished` 0x00718730 answers true) the controller
/// leaves the screen mode for the standing base slot: the base request filed while it was open becomes the mode.
#[test]
fn gui_is_finished_0x00718730_closed_screen_takes_the_base_slot() {
    let mut world = World::default();
    world.enter_gui_mode(false);
    world.set_game_mode(GameMode::Combat, false);
    world.tick(1.0);
    world.leave_gui_mode();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Gui);

    let mut world = World::default();
    world.enter_gui_mode(false);
    world.leave_gui_mode();
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Explore,
        "the base the screen was entered from"
    );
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
    assert!(
        world.takes_request_now(),
        "a byte read with no store (0x00838210): asking again answers the same"
    );
    assert_eq!(world.game_mode_controller().requests().len(), 1);
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Gui);
}

/// Interruptible opens the take only through the stack (0x00640CC1): with the stack empty the open screen, neither
/// finished nor a base mode, shuts the gate and a base request waits in the base slot.
#[test]
fn gui_is_interruptible_0x00718740_opens_nothing_with_the_stack_empty() {
    let mut world = World::default();
    world.enter_gui_mode(false);
    assert!(!world.takes_request_now(), "nothing on the stack");
    world.set_game_mode(GameMode::Combat, false);
    assert!(
        world.game_mode_controller().requests().is_empty(),
        "a base request is not stacked"
    );
    assert!(!world.takes_request_now());
    assert!(!world.takes_base_request_now());
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
    assert_eq!(world.game_mode_controller().base_request_mode(), GameMode::Combat);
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
