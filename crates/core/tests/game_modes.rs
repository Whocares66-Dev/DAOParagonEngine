//! The game mode controller's switch: the requests it clears (`GameModeController::SwitchMode` 0x00641D30) and the second take
//! that a request from the base slot is given once the old mode has left.
//!
//! The game mode controller's contracts: what a request does when it is made, and what a mode's enter or leave does.

mod common;

use paragon_core::mode_effects::leave_resets_camera;
use paragon_core::screens::saving_enabled;
use paragon_core::{EffectData, GameMode, ObjectType, World};

/// `switch_mode_clears_the_stack_for_the_pregame_mode`: 0x00641EA7, the mode 8 test, then `ClearRequests`: the
/// requests behind the one taken are dropped at the switch.
#[test]
fn switch_mode_clears_the_stack_for_the_pregame_mode() {
    let mut world = World::default();
    world.switch_mode(GameMode::Cutscene, true);
    world.switch_mode(GameMode::Pregame, false);
    world.switch_mode(GameMode::Movie, false);
    assert_eq!(world.interface.mode_requests.len(), 2);
    world.leave_cutscene();
    assert_eq!(world.interface.game_mode, GameMode::Pregame);
    assert!(world.interface.mode_requests.is_empty());
}

/// `switch_mode_clears_the_stack_for_a_load_but_kind_3`: 0x00641EA0, the loading mode's kind 3 skips `ClearRequests`, any other
/// kind clears.
#[test]
fn switch_mode_clears_the_stack_for_a_load_but_kind_3() {
    for (kind, kept) in [(3, 1), (7, 0)] {
        let mut world = World::default();
        world.switch_mode(GameMode::Cutscene, true);
        world.switch_mode(GameMode::Loading, false);
        world.switch_mode(GameMode::Movie, false);
        world.interface.loading_kind = kind;
        world.leave_cutscene();
        assert_eq!(world.interface.game_mode, GameMode::Loading);
        assert_eq!(world.interface.mode_requests.len(), kept, "kind {kind}");
    }
}

/// `switch_mode_takes_a_second_request_after_the_leave`: 0x00641DE9, a base-slot request with a request put on the stack by
/// the old mode's leave is replaced by it (0x00641DF0 not taken).
#[test]
fn switch_mode_takes_a_second_request_after_the_leave() {
    let mut world = World::default();
    world.switch_mode(GameMode::Dialog, true);
    world.switch_mode(GameMode::Explore, false);
    assert!(world.interface.mode_requests.is_empty());
    world.leave_dialogue_with(|w| w.switch_mode(GameMode::Movie, false));
    assert_eq!(world.interface.game_mode, GameMode::Movie);
}

/// `GameModeController::SetGameMode` 0x006414A0 at 0x006416C4: a base mode whose no-saving byte is set (combat, dead) turns
/// saving off when it is asked for, even while it only waits behind a full-screen screen (which leaves the flag alone).
#[test]
fn set_game_mode_turns_saving_off_at_the_request_of_a_no_saving_base_mode() {
    let (mut w, _) = common::world();
    w.switch_mode(GameMode::Explore, true);
    w.enter_gui_mode(false);
    assert!(saving_enabled(&w), "the screen leaves the flag on");
    w.switch_mode(GameMode::Combat, false);
    assert_eq!(
        w.interface.game_mode,
        GameMode::Gui,
        "the request waits under the screen"
    );
    assert!(!saving_enabled(&w), "saving went off with the request");
}

/// `GameModeController::RequestCameraReset` 0x006949C0: asked by the movie mode's leave (`GameModeMovie::Leave` 0x006DBE20, the
/// call at 0x006DBE46) and the cutscene's (its Leave), not by explore's.
#[test]
fn request_camera_reset_is_asked_by_the_movie_and_cutscene_leaves() {
    assert!(leave_resets_camera(GameMode::Movie));
    assert!(leave_resets_camera(GameMode::Cutscene));
    assert!(!leave_resets_camera(GameMode::Explore));
}

/// `GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0: a conversation's enter stops the visuals of the valid type 2
/// effects of what its slot 0x94 answers for (0x007F30A1); a live creature keeps its own, and an invalid effect is not matched
/// (`InvalidWordIs`).
#[test]
fn clear_type_2_effect_visuals_spares_a_live_creature_and_an_invalid_effect() {
    let (mut w, area) = common::world();
    let effect = |invalid| EffectData {
        kind: 2,
        invalid,
        ..EffectData::default()
    };
    let live = common::creature(&mut w, area, 1, [0.0; 3]);
    let prop = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
    w.get_mut(live).unwrap().effects.push(effect(false));
    w.get_mut(prop).unwrap().effects.extend([effect(false), effect(true)]);
    w.switch_mode(GameMode::Explore, true);
    w.switch_mode(GameMode::Dialog, true);
    assert!(
        !w.get(live).unwrap().effects[0].visual_stopped,
        "a live creature keeps its visual"
    );
    let stopped: Vec<bool> = w.get(prop).unwrap().effects.iter().map(|e| e.visual_stopped).collect();
    assert_eq!(stopped, [true, false], "only the valid effect's visual stops");
}

/// `MovementController::DirectionToTarget` 0x00A63770, at 0x00A637E2 (`Vector3::Normalized`): a creature on its aim point,
/// closer than a squared length of 1e-6 in all three axes, faces +x; a delta over it faces its own direction, a nearly
/// vertical one by its plane part.
#[test]
fn direction_to_target_faces_plus_x_only_below_a_squared_millionth_in_three_axes() {
    use paragon_core::strafe::aim_yaw;
    let plus_x = f32::atan2(-1.0, 0.0);
    assert_eq!(aim_yaw([0.0; 3], [0.0; 3]), plus_x);
    assert_eq!(aim_yaw([0.0; 3], [0.0005, 0.0, 0.0005]), plus_x);
    assert_eq!(aim_yaw([0.0; 3], [0.0, 2.0, 0.0]), 0.0, "along +y");
    assert_eq!(
        aim_yaw([0.0; 3], [0.0, 0.0001, 3.0]),
        0.0,
        "a delta nearly vertical keeps its plane direction"
    );
}

/// `GameModePregame::MakeCreditsFileName` 0x0064CD70: the name lowercased (A to Z only, 0x0064CE01), its spaces removed
/// (0x0064CE49), then `_`, the language and `.cre`.
#[test]
fn make_credits_file_name_lowercases_and_closes_up_the_name() {
    use paragon_core::mode_effects::credits_file_name;
    assert_eq!(credits_file_name("Dao", "en-us"), "dao_en-us.cre");
    assert_eq!(
        credits_file_name("Awakening Credits", "de-de"),
        "awakeningcredits_de-de.cre"
    );
    assert_eq!(credits_file_name("dao", ""), "dao_.cre");
}

/// `take_request_gate_waits_under_a_mode_that_takes_none`: 0x00640CAE and 0x00640CC1, a request is taken with no mode, under a
/// base mode, under a finished mode, and under an interruptible mode only with the stack not empty.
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

/// `set_game_mode_files_and_the_update_takes`: 0x006414A0 files a base request and switches nothing; the update's take
/// (0x00640C60) acts on it at the next tick, 0x00641EB7 zeroing the slot's force once taken.
#[test]
fn set_game_mode_files_and_the_update_takes() {
    let mut world = World::default();
    world.interface.set_game_mode(GameMode::Combat, false);
    assert_eq!(world.interface.game_mode, GameMode::Explore);
    world.tick(1.0);
    assert_eq!(world.interface.game_mode, GameMode::Combat);
    assert!(!world.interface.base_force && !world.interface.base_pending);
    // An unforced request for the current mode is dropped, a forced one is taken (0x00640D3E, 0x00640D45).
    world.interface.set_game_mode(GameMode::Combat, false);
    world.tick(2.0);
    assert!(world.next_due_to().is_some(), "the first switch's event");
    assert!(world.next_due_to().is_none());
    world.interface.set_game_mode(GameMode::Combat, true);
    world.tick(3.0);
    assert!(world.next_due_to().is_some());
}

/// `take_request_waits_under_a_mode_that_takes_none`: 0x00640CAE and 0x00640CC1, a request made under a cutscene waits across
/// updates, and is taken when the cutscene finishes; under a screen (interruptible) a stack request is taken at once.
#[test]
fn take_request_waits_under_a_mode_that_takes_none() {
    let mut world = World::default();
    world.switch_mode(GameMode::Cutscene, true);
    world.interface.set_game_mode(GameMode::Movie, false);
    world.tick(1.0);
    world.tick(2.0);
    assert_eq!(world.interface.game_mode, GameMode::Cutscene);
    assert_eq!(world.interface.mode_requests.len(), 1);
    world.leave_cutscene();
    assert_eq!(world.interface.game_mode, GameMode::Movie);

    let mut world = World::default();
    world.enter_gui_mode(false);
    world.interface.set_game_mode(GameMode::Combat, false);
    world.tick(1.0);
    assert_eq!(
        world.interface.game_mode,
        GameMode::Gui,
        "a base request waits for the screen to close"
    );
    world.interface.set_game_mode(GameMode::Movie, false);
    world.tick(2.0);
    assert_eq!(
        world.interface.game_mode,
        GameMode::Movie,
        "a stack request interrupts the screen"
    );
}

/// Fixture: the base game's credits file in the entries' list.
const FIXTURE_BASE_FILE: &str = "dao_en-us.cre";
/// Fixture: an add-in's credits file in the entries' list.
const FIXTURE_ADDIN_FILE: &str = "awakening_en-us.cre";
/// Fixture: the options' language.
const FIXTURE_LANGUAGE: &str = "en-us";
/// Fixture: the base entry's title.
const FIXTURE_BASE_TITLE: &str = "Dragon Age: Origins";

/// `RefreshCreditEntriesMessage` 0x0064D7A0: the base entry first, then each add-in of the manager's list with a credits
/// resource, in the list's order (the loop 0x0064D920 to 0x0064DA4E, `HasResource` 0x004C5E40 tested at 0x0064D99E); an
/// add-in without one adds none, and its name is lowercased with its spaces removed for the file.
#[test]
fn handle_message_refresh_credit_entries_message_0x0064d7a0_lists_base_then_add_ins_with_credits() {
    use paragon_core::mode_effects::handle_message_refresh_credit_entries_message;
    let add_ins = [
        ("PRC_CP1_Cailan", "Cailan"),
        ("Without Credits", "None"),
        ("Awakening", "Awakening"),
    ];
    let has = |file: &str| file == "prc_cp1_cailan_en-us.cre" || file == FIXTURE_ADDIN_FILE;
    let entries = handle_message_refresh_credit_entries_message(FIXTURE_BASE_TITLE, &add_ins, FIXTURE_LANGUAGE, has);
    let got: Vec<(&str, &str)> = entries
        .iter()
        .map(|e| (e.title.as_str(), e.file_name.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            (FIXTURE_BASE_TITLE, FIXTURE_BASE_FILE),
            ("Cailan", "prc_cp1_cailan_en-us.cre"),
            ("Awakening", FIXTURE_ADDIN_FILE),
        ]
    );
    let alone = handle_message_refresh_credit_entries_message(FIXTURE_BASE_TITLE, &[], FIXTURE_LANGUAGE, |_| true);
    assert_eq!(alone.len(), 1, "no add-ins: the base game's entry alone");
}

/// `GameModePregame::HandleMessage_ShowCreditsMessage` 0x0064D050: the entry n names the credits, the chargen flag is
/// n != 0 (0x0064D0A2), and n at or past the entries' size, or negative (unsigned `JAE` at 0x0064D09F), does nothing.
#[test]
fn handle_message_show_credits_message_takes_entry_n_or_nothing() {
    use paragon_core::mode_effects::{CreditEntry, handle_message_show_credits_message};
    let entry = |file: &str| CreditEntry {
        title: String::new(),
        file_name: file.into(),
    };
    let entries = [entry(FIXTURE_BASE_FILE), entry(FIXTURE_ADDIN_FILE)];
    assert_eq!(
        handle_message_show_credits_message(&entries, 0),
        Some((FIXTURE_BASE_FILE, false))
    );
    assert_eq!(
        handle_message_show_credits_message(&entries, 1),
        Some((FIXTURE_ADDIN_FILE, true))
    );
    assert_eq!(handle_message_show_credits_message(&entries, 2), None);
    assert_eq!(handle_message_show_credits_message(&entries, -1), None);
    assert_eq!(handle_message_show_credits_message(&[], 0), None);
}

/// `ShowPartyPickerMessage`'s handler 0x007183A0 files `SetGameMode(12, 0, 0)` (CALL 0x007183B1): filed, nothing switched; the
/// controller's update takes it (CALL 0x00641F9A) from a base mode and from a screen, the screen's mode left first, and under a
/// conversation it waits until the conversation ends (0x00640CAE). The take is `TakeRequest` 0x00640C60, whose gate (0x00640C84,
/// 0x00640CC1) asks the current mode: a base mode takes it; a cutscene (`IsFinished` 0x006922D0), a movie (0x006DC3A0) and the
/// loading mode (0x006C51E0, 0x006C58C0) answer from their state; a screen is interruptible while open (0x00718740) and finished (0x00718730) once closed;
/// character creation's slots (0x00719260, 0x00719250) are the host's.
#[test]
fn set_game_mode_0x006414a0_files_the_picker_and_the_update_takes_it() {
    let mut world = World::default();
    world.interface.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(world.interface.game_mode, GameMode::Explore, "filed, not switched");
    world.tick(1.0);
    assert_eq!(world.interface.game_mode, GameMode::PartyPicker);

    let mut world = World::default();
    world.enter_gui_mode(false);
    world.interface.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(world.interface.game_mode, GameMode::Gui);
    world.tick(1.0);
    assert_eq!(world.interface.game_mode, GameMode::PartyPicker);
    assert_eq!(world.interface.previous_game_mode, GameMode::Gui);

    let mut world = World::default();
    world.switch_mode(GameMode::Dialog, true);
    world.interface.set_game_mode(GameMode::PartyPicker, false);
    world.tick(1.0);
    assert_eq!(
        world.interface.game_mode,
        GameMode::Dialog,
        "a conversation takes no request"
    );

    // The start menu is interruptible (GameModePregame vftable 0x00B06CE4, slot 12 +0x30 = 0x004137C0, `MOV AL,1; RET`).
    let mut world = World::default();
    world.switch_mode(GameMode::Pregame, true);
    world.interface.set_game_mode(GameMode::PartyPicker, false);
    world.tick(1.0);
    assert_eq!(world.interface.game_mode, GameMode::PartyPicker);
}

/// `GameModePartyPicker::IsFinished` 0x0076AAB0 (`MOV AL, [ECX + 0x98]`) is the picker's slot 11, and its slots 10 and 12 are the false
/// stub: a request filed while the picker is up (a script's SetGameMode, 0x0065E511) waits on the stack, and once the closing step has
/// set the byte the controller's take serves the stack before the base slot (0x00640C60).
/// Fixture: the second frame's time, in seconds.
const SECOND_FRAME: f64 = 2.0;
/// Fixture: the third frame's time, in seconds.
const THIRD_FRAME: f64 = 3.0;

#[test]
fn party_picker_is_finished_0x0076aab0_holds_requests_until_the_closing_step_ends() {
    let mut world = World::default();
    world.interface.set_game_mode(GameMode::PartyPicker, false);
    world.tick(1.0);
    assert_eq!(world.interface.game_mode, GameMode::PartyPicker);
    assert!(!world.interface.picker_finished, "the constructor clears +0x98");
    world.interface.set_game_mode(GameMode::Gui, false);
    world.tick(SECOND_FRAME);
    assert_eq!(
        world.interface.game_mode,
        GameMode::PartyPicker,
        "+0x98 clear: the take waits"
    );
    assert!(world.mode_request_waits(GameMode::Gui));
    world.interface.finish_party_picker();
    assert!(world.interface.picker_finished);
    world.tick(THIRD_FRAME);
    assert_eq!(
        world.interface.game_mode,
        GameMode::Gui,
        "the stack's request is taken before the base slot's explore"
    );
    assert!(!world.mode_request_waits(GameMode::Gui));
    // With nothing on the stack the finished picker falls back to the base slot.
    let mut world = World::default();
    world.interface.set_game_mode(GameMode::PartyPicker, false);
    world.tick(1.0);
    world.interface.finish_party_picker();
    world.tick(SECOND_FRAME);
    assert_eq!(world.interface.game_mode, GameMode::Explore);
}

/// `GameModeMovie::Finish` 0x006DC040 clears +0x84 (0x006DC0F9) before `ReturnToStartMenu(0)` files GM_PREGAME (0x005DD51F): a
/// movie playing (+0x84 set by `ForScript_PlayMovie`, 0x006DC713) takes no request; once finished, the controller's update takes
/// it straight, with no stop at the standing base mode between (one event 60, Movie to Pregame).
#[test]
fn movie_finish_clears_the_byte_then_the_update_takes_the_start_menu() {
    let mut world = World::default();
    world.interface.play_movie();
    world.tick(1.0);
    assert_eq!(world.interface.game_mode, GameMode::Movie);
    world.return_to_start_menu(false);
    world.tick(world.now);
    assert_eq!(
        world.interface.game_mode,
        GameMode::Movie,
        "+0x84 still set: IsFinished 0x006DC3A0 false"
    );
    world.interface.movie.finish();
    world.return_to_start_menu(false);
    world.tick(world.now);
    assert_eq!(world.interface.game_mode, GameMode::Pregame);
    let mut told = Vec::new();
    while let Some((_, q)) = world.next_due_to() {
        told.push(q.event.ints);
    }
    assert_eq!(
        told.last(),
        Some(&vec![GameMode::Pregame as i32, GameMode::Movie as i32])
    );
}
