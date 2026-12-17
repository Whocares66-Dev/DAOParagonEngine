use super::*;
use crate::math::Vec3;

/// `GameModePartyPicker::Update` 0x0076C720 writes the movie's two mouse-over texts from the entry under the
/// cursor: the creature's name (0x0076C9C4) and the description (0x0076CAC3), string 0x4F7B7's text, the level and
/// the class.
#[test]
fn update_0x0076c720_an_entry_under_the_cursor_gives_its_name_and_description() {
    let description = crate::gui::mode_effects::PartyPickerPhase::mouse_over_description("Level", 9, "Rogue");
    let view = PickerView {
        over: Some((40, "Leliana".to_owned(), description)),
        ..PickerView::default()
    };
    assert_eq!(view.get(&["MouseOverName"]).as_deref(), Some("Leliana"));
    assert_eq!(view.get(&["MouseOverDescription"]).as_deref(), Some("Level 9 Rogue"));
}

/// The cursor off every entry: both texts are the empty string (0x00ADEF14 assigned at 0x0076C94B and 0x0076C96D),
/// not absent.
#[test]
fn update_0x0076c720_no_entry_under_the_cursor_empties_both_texts() {
    let mut view = PickerView {
        over: Some((40, "Leliana".to_owned(), "Level 9 Rogue".to_owned())),
        ..PickerView::default()
    };
    view.over = None;
    assert_eq!(view.get(&["MouseOverName"]).as_deref(), Some(""));
    assert_eq!(view.get(&["MouseOverDescription"]).as_deref(), Some(""));
}

/// `GameModePartyPicker::Leave` (0x0076BEC0) calls `CCArea::RestorePreviousActive` (0x00707020, CALL at
/// 0x0076C064): the area kept when the stage was made current is current again and no longer kept; a second close
/// changes nothing.
#[test]
fn game_mode_party_picker_leave_0x0076bec0_makes_the_area_played_current_again() {
    let (mut previous, mut current) = (None, "camp");
    make_stage_current(true, Some(&"stage"), &mut previous, &mut current);
    assert_eq!((previous, current), (Some("camp"), "stage"));
    make_stage_current(false, Some(&"stage"), &mut previous, &mut current);
    assert_eq!((previous, current), (None, "camp"));
    make_stage_current(false, Some(&"stage"), &mut previous, &mut current);
    assert_eq!((previous, current), (None, "camp"));
}

/// `GUIPartyPicker::OnShow` 0x0072B5B0 keeps the pause and lifts it; `Close` 0x0072B550 puts it back.
#[test]
fn the_pickers_scene_lifts_the_pause_and_gives_it_back() {
    let mut world = World::default();
    world.set_paused(true, false);
    let kept = kept_pause_lifted(&mut world);
    assert!(kept);
    assert!(!world.paused());
    world.set_paused(kept, false);
    assert!(world.paused());
}

/// `HandleMessage_ExitPartyPickerMessage` (0x00765960): the cover scene shown and its byte cleared, the closing
/// begun; a second exit begins the wait again, but the cover is already up, so `ShowScene` 0x0060AEB0 skips its
/// OnShow (0x0060AFA3) and a byte already set stays set: no second cover, the close not held back.
#[test]
fn exit_party_picker_0x00765960_shows_the_cover_and_begins_the_close() {
    let mut t = Tree {
        fade_complete: true,
        ..Default::default()
    };
    handle_message_exit_party_picker_message(&mut t);
    assert!(t.up(Screen::FadeToBlackLoading));
    assert!(!t.fade_complete);
    assert!(t.picker_phase.closing && !t.picker_phase.opening);
    t.fade_complete = true;
    handle_message_exit_party_picker_message(&mut t);
    assert!(t.fade_complete, "the cover is up: its OnShow is not run again");
    assert!(t.picker_phase.closing);
    assert!(t.up(Screen::FadeToBlackLoading));
    assert!(
        !t.full_screens.ids().contains(&Screen::FadeToBlackLoading),
        "shown by `ShowScene`, on no stack"
    );
}

/// 0x0076597B: the exit sets the cover wait (+0xD4) back to 0, so time already waited, as on a second exit, is
/// dropped: the close waits a full `PICKER_COVER_WAIT` from the exit.
#[test]
fn the_exit_begins_the_cover_wait_again() {
    use crate::gui::mode_effects::{PICKER_COVER_WAIT, PickerStep};
    let mut t = Tree::default();
    handle_message_exit_party_picker_message(&mut t);
    assert_eq!(t.picker_phase.update(PICKER_COVER_WAIT * 0.75, false), PickerStep::Wait);
    handle_message_exit_party_picker_message(&mut t);
    assert_eq!(t.picker_phase.waited, 0.0);
    assert_eq!(t.picker_phase.update(PICKER_COVER_WAIT * 0.5, false), PickerStep::Wait);
    assert_eq!(t.picker_phase.update(PICKER_COVER_WAIT * 0.5, false), PickerStep::Close);
}

/// 0x00765977-0x00765981: the exit writes only the wait (+0xD4) and the closing flag (+0xA1); the opening (+0xA0)
/// and finished (+0x98) flags stay as they were.
#[test]
fn the_exit_leaves_the_opening_and_finished_flags() {
    for (opening, finished) in [(true, false), (false, true), (true, true)] {
        let mut t = Tree::default();
        t.picker_phase.opening = opening;
        t.picker_phase.finished = finished;
        handle_message_exit_party_picker_message(&mut t);
        assert!(t.picker_phase.closing);
        assert_eq!(t.picker_phase.opening, opening);
        assert_eq!(t.picker_phase.finished, finished);
    }
}

/// Exit / Escape (0x00765960) raises no event: no PARTYPICKER_CLOSED, no member added or dropped (DAOLib
/// PARTY.md:403).
#[test]
fn the_exit_raises_no_event() {
    let mut world = World::default();
    let mut t = Tree {
        picker: Some(PickerView::default()),
        ..Default::default()
    };
    let mut log = Vec::new();
    assert!(message(
        "GameModeController.ExitPartyPickerMessage",
        &mut t,
        &mut world,
        &mut log
    ));
    assert!(t.picker_phase.closing);
    assert!(world.take_due_for_test().is_empty());
}

/// 0x007281C0: the cover shown while it is not up clears its byte (+0xC0), set by an earlier FadeComplete, also
/// after an earlier cover was hidden (`GameModePartyPicker::Enter` 0x0076CF40 after the opening's end, 0x0076C720).
/// 0x0060AFA3: `ShowScene` skips a scene already up (+0xBC), so the cover's OnShow is not run: its byte stays as it
/// was, set or not, and the cover is up once, on no stack.
#[test]
fn on_show_0x007281c0_clears_the_byte_as_the_cover_comes_up() {
    let mut t = Tree {
        fade_complete: true,
        ..Default::default()
    };
    gui_fade_to_black_loading_on_show(&mut t);
    assert!(t.up(Screen::FadeToBlackLoading));
    assert!(!t.fade_complete);
    for byte in [true, false] {
        t.fade_complete = byte;
        gui_fade_to_black_loading_on_show(&mut t);
        assert_eq!(t.fade_complete, byte);
        assert!(t.up(Screen::FadeToBlackLoading));
        assert!(
            !t.full_screens.ids().contains(&Screen::FadeToBlackLoading),
            "shown by `ShowScene`, on no stack"
        );
    }
    assert!(fade_message("GUIFadeToBlackLoading.FadeComplete", &mut t));
    t.full_screens.close(Screen::FadeToBlackLoading);
    gui_fade_to_black_loading_on_show(&mut t);
    assert!(t.up(Screen::FadeToBlackLoading));
    assert!(!t.fade_complete);
}

/// While the party picker opens and closes, its cover (scene 0x22, shown by `GameModePartyPicker::Enter`
/// 0x0076CF40 and the exit 0x00765960 through `ShowScene`, slot 0x34, and closed by the update 0x0076C720 and the
/// leave 0x0076BEC0 through `CloseScene`) shall stand on no full-screen stack, so the screens ask for no GUI mode:
/// once the picker has finished (+0x98, `IsFinished` 0x0076AAB0), the controller's update (`TakeRequest`
/// 0x00640C60) shall take the base request, explore, and no GUI mode (#508).
#[test]
fn the_pickers_cover_asks_no_gui_mode_and_the_finished_picker_returns_to_explore() {
    use crate::game_modes::game_mode_controller::NoHost;
    use crate::gui::full_screen::GuiModeFollow;
    let mut world = World::default();
    world.set_game_mode(GameMode::Explore, true);
    world.update_game_mode(&mut NoHost);
    world.set_game_mode(GameMode::PartyPicker, false);
    world.update_game_mode(&mut NoHost);
    assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
    let mut t = Tree {
        front_end: crate::gui::tree::IN_GAME,
        ..Default::default()
    };
    let mut follow = GuiModeFollow::default();
    // The enter: the cover up, the opening's wait.
    gui_fade_to_black_loading_on_show(&mut t);
    t.picker_phase = crate::gui::mode_effects::PartyPickerPhase::entered();
    t.follow_gui_mode(&mut world, &mut follow);
    assert!(t.up(Screen::FadeToBlackLoading));
    assert!(!t.any_screen(), "the cover is on no stack");
    // The opening's end: the cover closed, the picker's scene up.
    t.full_screens.close(Screen::FadeToBlackLoading);
    t.full_screens.show_only(Screen::PartyPicker);
    t.follow_gui_mode(&mut world, &mut follow);
    // The exit, then the close: the cover up over the picker, then both closed and the mode finished.
    handle_message_exit_party_picker_message(&mut t);
    t.follow_gui_mode(&mut world, &mut follow);
    t.full_screens.close(Screen::FadeToBlackLoading);
    t.full_screens.hide_and_unstack(Screen::PartyPicker);
    t.follow_gui_mode(&mut world, &mut follow);
    world.finish_party_picker();
    world.update_game_mode(&mut NoHost);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
}

/// `GameModePartyPicker::Enter` 0x0076CF40 shows the cover (CALL 0x0076D156) and sets the opening (+0xA0,
/// 0x0076D160) with the wait at 0 (0x0076D15A); it hides nothing, so the opening waits on the cover's own byte: not
/// ready, Wait; once the cover's FadeComplete has come, Open.
#[test]
fn game_mode_party_picker_enter_0x0076cf40_puts_the_cover_up_and_waits_on_it() {
    use crate::gui::mode_effects::{PartyPickerPhase, PickerStep};
    let mut t = Tree::default();
    gui_fade_to_black_loading_on_show(&mut t);
    t.picker_phase = PartyPickerPhase::entered();
    assert!(t.up(Screen::FadeToBlackLoading));
    assert_eq!(t.picker_phase.update(0.5, t.fade_complete), PickerStep::Wait);
    assert!(t.up(Screen::FadeToBlackLoading));
    assert!(fade_message("GUIFadeToBlackLoading.FadeComplete", &mut t));
    assert_eq!(t.picker_phase.update(0.25, t.fade_complete), PickerStep::Open);
}

/// `GameModePartyPicker::Enter` 0x0076CF40: the entry under the cursor (+0x9C) is cleared (0x0076D028) and every
/// chosen slot (+0x124) set to -1 (0x0076D0B1): a picker made anew holds no choice and nothing under the pointer.
#[test]
fn game_mode_party_picker_enter_0x0076cf40_starts_with_no_choice_and_nothing_under_the_pointer() {
    let view = PickerView::default();
    assert!(view.chosen.is_empty());
    assert!(view.over.is_none());
}

/// `FadeCompleteMessage`'s handler (0x007281B0) sets the cover's byte; another of the cover's messages is not
/// taken. It only sets the byte (0x007281B2), never toggles or clears it, and touches nothing else of the scene: a
/// second FadeComplete leaves it set, no screen is shown and the picker's phase stays as it was.
#[test]
fn fade_complete_0x007281b0_sets_the_covers_byte_and_nothing_else() {
    let mut t = Tree::default();
    t.picker_phase.closing = true;
    assert!(!fade_message("GUIFadeToBlackLoading.Other", &mut t));
    assert!(!t.fade_complete);
    assert!(fade_message("GUIFadeToBlackLoading.FadeCompleteMessage", &mut t));
    assert!(fade_message("GUIFadeToBlackLoading.FadeComplete", &mut t));
    assert!(t.fade_complete);
    assert!(t.picker_phase.closing && !t.picker_phase.opening);
    assert!(t.full_screens.is_empty());
}

/// The exit (0x00765960) shows the cover, whose OnShow 0x007281C0 clears the byte; only the cover's FadeComplete
/// after it (0x007281B0) sets it again, which is what the close waits for.
#[test]
fn the_byte_the_exit_clears_is_set_again_by_the_covers_fade_complete() {
    let mut t = Tree {
        fade_complete: true,
        ..Default::default()
    };
    handle_message_exit_party_picker_message(&mut t);
    assert!(!t.fade_complete);
    assert!(fade_message("GUIFadeToBlackLoading.FadeComplete", &mut t));
    assert!(t.fade_complete);
}

/// `SubmitPartyChanges` is ignored while the mode opens (+0xA0, 0x0076708C) or leaves (+0xA1, 0x00767060): the
/// message is taken and nothing is done.
#[test]
fn submit_party_changes_is_ignored_while_the_mode_opens_or_leaves() {
    for (opening, closing) in [(true, false), (false, true)] {
        let mut world = World::default();
        let mut t = Tree {
            picker: Some(PickerView::default()),
            ..Default::default()
        };
        t.picker_phase.opening = opening;
        t.picker_phase.closing = closing;
        let mut log = Vec::new();
        assert!(message(
            "GameModeController.SubmitPartyChanges",
            &mut t,
            &mut world,
            &mut log
        ));
        assert!(!t.up(Screen::FadeToBlackLoading), "no exit");
        assert_eq!(t.picker_phase.closing, closing);
        assert_eq!(t.picker_phase.opening, opening);
        assert!(world.take_due_for_test().is_empty(), "no party changes");
    }
}

fn submit(t: &mut Tree, world: &mut World) -> bool {
    message("GameModeController.SubmitPartyChanges", t, world, &mut Vec::new())
}

/// 0x00767097 then 0x007670BC: Submit applies the changes (ApplyPartyChanges 0x00766C10, PARTYPICKER_CLOSED among
/// them) and then exits: the events are queued and the cover is up with the closing begun.
#[test]
fn submit_applies_the_changes_then_exits() {
    let mut world = World::default();
    let mut t = Tree {
        picker: Some(PickerView::default()),
        ..Default::default()
    };
    assert!(submit(&mut t, &mut world));
    let events: Vec<i32> = world.take_due_for_test().iter().map(|(_, e)| e.kind).collect();
    assert!(events.contains(&crate::game_modes::screens::PARTYPICKER_CLOSED));
    assert!(t.up(Screen::FadeToBlackLoading));
    assert!(t.picker_phase.closing);
    assert_eq!(t.picker_phase.waited, 0.0);
}

/// Submit's exit is Escape's (0x00765960): the closing it sets makes a second Submit ignored (0x00767095), so the
/// changes are applied once.
#[test]
fn a_second_submit_after_the_exit_applies_nothing() {
    let mut world = World::default();
    let mut t = Tree {
        picker: Some(PickerView::default()),
        ..Default::default()
    };
    assert!(submit(&mut t, &mut world));
    let first = world.take_due_for_test().len();
    assert!(first > 0);
    assert!(submit(&mut t, &mut world));
    assert!(world.take_due_for_test().is_empty());
    assert!(t.up(Screen::FadeToBlackLoading));
    assert!(
        !t.full_screens.ids().contains(&Screen::FadeToBlackLoading),
        "shown by `ShowScene`, on no stack"
    );
}

/// A picker whose chosen are the hero and one ACTIVE follower (slot 1), with the status given.
fn unselect_scene(status: i32) -> (World, Tree, u32) {
    let mut world = World::default();
    let area = world.module();
    let follower = world.add(
        crate::world::state::object::ObjectType::Creature,
        "morrigan",
        "morrigan",
        area,
        Vec3::ZERO,
    );
    crate::game::party::membership::set_follower_state(&mut world, follower, crate::game::party::membership::ACTIVE);
    world.interface_mut().party_picker = status;
    let t = Tree {
        picker: Some(PickerView {
            chosen: vec![world.hero(), follower],
            locked: vec![world.hero()],
            ..Default::default()
        }),
        ..Default::default()
    };
    (world, t, follower)
}

fn unselect(t: &mut Tree, world: &mut World, slot: usize) -> bool {
    message(
        &format!("GameModeController.UnselectPartyMemberMessage {slot}"),
        t,
        world,
        &mut Vec::new(),
    )
}

/// 0x007671D0 then 0x00767214: a deselect plays no Click, and the message is handled.
#[test]
fn unselect_party_member_0x00767100_deselect_plays_no_click() {
    let (mut world, mut t, _) = unselect_scene(crate::game_modes::screens::PP_GUI_STATUS_USE);
    assert!(unselect(&mut t, &mut world, 1));
    assert!(t.gui_sounds.is_empty());
    assert_eq!(t.picker.as_ref().unwrap().chosen, [world.hero()]);
}

/// 0x007671DA to 0x007671FE: where nothing is deselected (the status not USE, a free slot, the leader's) the Click
/// (`PlayGUISound(0x40, "Click")`) plays, and the message is still handled (`MOV AL, 0x1` at 0x00767214).
#[test]
fn unselect_party_member_0x00767100_clicks_where_nothing_is_deselected_and_is_handled() {
    for (status, slot) in [
        (1, 1),
        (crate::game_modes::screens::PP_GUI_STATUS_USE, 2),
        (crate::game_modes::screens::PP_GUI_STATUS_USE, 0),
    ] {
        let (mut world, mut t, follower) = unselect_scene(status);
        assert!(unselect(&mut t, &mut world, slot));
        assert_eq!(t.gui_sounds, [crate::game_modes::screens::PICKER_CLICK]);
        assert_eq!(t.picker.as_ref().unwrap().chosen, [world.hero(), follower]);
    }
}

/// 0x007672A2: Remove All is always handled, and each of its four unselects that deselects nothing plays the Click:
/// while the status is not USE all four, while it is USE the three slots but the follower's.
#[test]
fn clear_party_picker_0x00767230_is_handled_and_clicks_per_slot_left_alone() {
    for (status, clicks, left) in [(1, 4, 2), (crate::game_modes::screens::PP_GUI_STATUS_USE, 3, 1)] {
        let (mut world, mut t, _) = unselect_scene(status);
        assert!(message(
            "GameModeController.ClearPartyPickerMessage",
            &mut t,
            &mut world,
            &mut Vec::new()
        ));
        assert_eq!(t.gui_sounds, vec![crate::game_modes::screens::PICKER_CLICK; clicks]);
        assert_eq!(t.picker.as_ref().unwrap().chosen.len(), left);
    }
}

/// The picker's own messages are taken only while its view is up; `ShowPartyPicker` always is, its handler
/// (0x007183A0) filing the mode's request with no test of a status.
#[test]
fn show_party_picker_0x007183a0_is_taken_with_no_picker_up() {
    let mut world = World::default();
    let mut t = Tree::default();
    let mut log = Vec::new();
    assert!(!message(
        "GameModeController.ClearPartyPicker",
        &mut t,
        &mut world,
        &mut log
    ));
    assert!(message(
        "GameModeController.ShowPartyPicker",
        &mut t,
        &mut world,
        &mut log
    ));
}

/// What the frame has in force in the tests: the frame effects by name, and the colour curve, none for the
/// default's.
type Frame = (Vec<&'static str>, Option<&'static str>);

/// `CCArea::ActivateSavingPrevious` 0x00707040 makes the stage current through `SetSceneActive` 0x0067C3B0, whose
/// `SetCurrentFrameEffects` 0x0067B1B0 puts the stage's own list (+0x5F4) and curve in force, the default curve
/// where the stage has none (+0x6CC 0); `RestorePreviousActive` 0x00707020 makes the area kept at +0x6E8 current
/// again, its list and curve with it.
#[test]
fn the_stage_is_current_while_the_picker_is_up_and_the_area_played_again_at_its_close() {
    let stage: Frame = (vec!["da_bloom", "da_hsvmatrix"], None);
    let mut frame: Frame = (vec!["da_bloom"], Some("cc_camp"));
    let mut previous = None;

    make_stage_current(true, Some(&stage), &mut previous, &mut frame);
    assert_eq!(frame.0, ["da_bloom", "da_hsvmatrix"]);
    assert_eq!(frame.1, None, "the stage has no curve: the default's");

    // Every frame the picker stays up: the area kept is still the one played, not the stage.
    make_stage_current(true, Some(&stage), &mut previous, &mut frame);
    assert_eq!(previous.as_ref().and_then(|p| p.1), Some("cc_camp"));

    make_stage_current(false, Some(&stage), &mut previous, &mut frame);
    assert_eq!(frame.0, ["da_bloom"]);
    assert_eq!(frame.1, Some("cc_camp"));
    assert!(previous.is_none());
}

/// 0x0067B1CB: a stage with an empty curve name, made current over an area with one, clears the area's slot
/// (ClearAreaColorCurve 0x00458A10): the default is drawn, not the curve of the area played.
#[test]
fn a_stage_without_a_curve_leaves_none_of_the_area_played_s() {
    let stage: Frame = (vec!["da_bloom"], Some(""));
    let mut frame: Frame = (vec!["da_bloom"], Some("cc_camp"));
    let mut previous = None;
    make_stage_current(true, Some(&stage), &mut previous, &mut frame);
    assert_eq!(crate::rendering::frame_effects::areas::curve_in_force(frame.1), None);
    make_stage_current(false, Some(&stage), &mut previous, &mut frame);
    assert_eq!(
        crate::rendering::frame_effects::areas::curve_in_force(frame.1),
        Some("cc_camp")
    );
}

/// `SetCurrentFrameEffects` 0x0067B1B0, as 0x00707040's `SetSceneActive(true)` reaches it: the stage's list
/// (+0x5F4), put in force in place of the list in force before, not merged with it (0x0067B1B7-0x0067B1BD), and,
/// where the stage has a curve (+0x6CC not 0), that curve (0x0067B1DA), not the default's and not the area
/// played's.
#[test]
fn activate_saving_previous_0x00707040_puts_the_stages_list_and_its_own_curve_in_force() {
    let stage: Frame = (vec!["da_hsvmatrix"], Some("cc_stage"));
    let mut frame: Frame = (vec!["da_bloom"], Some("cc_camp"));
    let mut previous = None;
    make_stage_current(true, Some(&stage), &mut previous, &mut frame);
    assert_eq!(frame, stage);
}

/// The area kept at +0x6E8 is the one played, and what is kept at the opening is what the frame had in force, whole
/// (the store at 0x0070705C, before `SetSceneActive`): while the stage stays current, frame after frame, it is not
/// replaced by the stage, the frame keeps the stage's, and the close (`RestorePreviousActive` 0x00707020) still
/// gives the area played back.
#[test]
fn activate_saving_previous_0x00707040_never_keeps_the_stage_itself() {
    let stage: Frame = (vec!["da_hsvmatrix"], None);
    let played: Frame = (vec!["da_bloom"], Some("cc_camp"));
    let mut frame = played.clone();
    let mut previous = None;
    for _ in 0..3 {
        make_stage_current(true, Some(&stage), &mut previous, &mut frame);
        assert_eq!(previous.as_ref(), Some(&played));
        assert_eq!(frame, stage);
    }
    make_stage_current(false, Some(&stage), &mut previous, &mut frame);
    assert_eq!(frame, played);
    // A close with nothing kept (the stage never made current) leaves the frame alone.
    make_stage_current(false, Some(&stage), &mut previous, &mut frame);
    assert_eq!(frame, played);
    assert!(previous.is_none());
}

/// Until the stage's set is made there is no stage to make current: the area played stays in force, and none is
/// kept.
#[test]
fn nothing_is_made_current_before_the_stage_is_read() {
    let mut frame: Frame = (vec!["da_bloom"], Some("cc_camp"));
    let mut previous = None;
    make_stage_current(true, None, &mut previous, &mut frame);
    assert!(previous.is_none());
    assert_eq!(frame.0, ["da_bloom"]);
    assert_eq!(frame.1, Some("cc_camp"));
}
