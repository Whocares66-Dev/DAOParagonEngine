use super::*;
use crate::input::modes::{InputModes, Slot};

/// Fixture: a tutorial session's number.
const SESSION: i32 = 3;

/// Each game mode's group, the one its enter activates in slot 0 (0x00890CA0) and its leave deactivates from it
/// (0x00890DB0), by its name:
/// - `GameModePartyPicker::Enter` (0x0076CF40, Activate at 0x0076CF9C) and `Leave` (0x0076BEC0, Deactivate at
///   0x0076C12D): "GameModePartyPicker" (0x00B12F6C); once the mode has switched away, the group in force is the
///   next mode's, never the picker's.
/// - `GameModePregame::Enter` (0x0064CB50, at 0x0064CBDA): "GameModePregame" (0x00B06C18), with or without a
///   level-up byte.
/// - `GameModeDialog::BeginConversation` (0x006913E0, at 0x00691716): "GameModeDialog" (0x00B0E600), with or
///   without a level-up under way.
/// - `GameModeGUI::Enter` (0x007187D0, at 0x00718847 in slot 0, 0x00718838) and `Leave` (0x007188C0, at
///   0x00718916): "GameModeGUI" (0x00B133C0), whether or not a level-up is under way.
/// - `GameModeFlyCam::Leave` (0x0076D560, at 0x0076D5AF from slot 0, 0x0076D59A): "GameModeFlyCam" (0x00B133D8),
///   leaving that slot empty.
/// - `GameModeExplore::Enter` (0x0070E820, `Activate("GameModeExplore")` at 0x0070E8C8): the explore mode's group.
/// - `GameModeDead::Leave` (0x0076E2D0, at 0x0076E347 from slot 0): "GameModeDead" (0x00B134E4), the dead mode's
///   group leaving the game mode's slot.
#[test]
fn each_game_modes_group_is_activated_and_deactivated_by_its_name() {
    for (mode, group, level_up_too) in [
        (GameMode::PartyPicker, Group::GameModePartyPicker, true),
        (GameMode::Pregame, Group::GameModePregame, true),
        (GameMode::Dialog, Group::GameModeDialog, true),
        (GameMode::Gui, Group::GameModeGUI, true),
        (GameMode::FlyCam, Group::GameModeFlyCam, false),
        (GameMode::Explore, Group::GameModeExplore, false),
        (GameMode::Dead, Group::GameModeDead, false),
    ] {
        assert_eq!(mode_group(mode, false), Some(group), "{mode:?}");
        if level_up_too {
            assert_eq!(mode_group(mode, true), Some(group), "{mode:?}, a level-up under way");
        }
        assert_eq!(group.name(), format!("{group:?}"));
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, group);
        assert_eq!(modes.slot(Slot::GameMode), Some(group.into()));
        modes.deactivate(Slot::GameMode, group);
        assert_eq!(modes.slot(Slot::GameMode), None);
    }
    for next in [
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
    ] {
        let group = mode_group(next, false);
        assert!(group.is_some());
        assert_ne!(group, Some(Group::GameModePartyPicker));
    }
}

/// `Deactivate` (0x00890DB0) empties the slot only when it holds the named group: the fly camera's and the dead
/// mode's leaves keep a different group in the game mode's slot, and do not touch the interface's slot.
#[test]
fn a_game_modes_leave_keeps_another_group_in_the_slot() {
    for group in [Group::GameModeFlyCam, Group::GameModeDead] {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.activate(Slot::Interface, group);
        modes.deactivate(Slot::GameMode, group);
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeExplore.into()));
        assert_eq!(modes.slot(Slot::Interface), Some(group.into()));
    }
}

/// The enter's push of `TrainingTutorialMode` (0x0070EA6D) where a training is under way, in explore and in combat,
/// even with the session not new; none without one.
#[test]
fn game_mode_explore_enter_0x0070e820_pushes_the_training_group_for_a_session() {
    assert_eq!(training_group(true, GameMode::Explore, SESSION, SESSION), Some(true));
    assert_eq!(training_group(true, GameMode::Combat, SESSION, SESSION), Some(true));
    assert_eq!(training_group(true, GameMode::Explore, 0, 0), None);
}

/// The tutorial's input group follows `SetTrainingMode`: pushed when a session begins in explore or combat and when
/// explore or combat is entered while it is set, never in another mode, popped when the session ends.
#[test]
fn training_tutorial_mode_is_pushed_by_a_session_in_explore_or_combat_and_popped_when_it_ends() {
    assert_eq!(training_group(false, GameMode::Explore, SESSION, 0), Some(true));
    assert_eq!(training_group(false, GameMode::Combat, SESSION, 0), Some(true));
    assert_eq!(training_group(false, GameMode::Dialog, SESSION, 0), None);
    assert_eq!(training_group(true, GameMode::Dialog, SESSION, SESSION), None);
    assert_eq!(training_group(true, GameMode::Explore, SESSION, SESSION), Some(true));
    assert_eq!(training_group(false, GameMode::Explore, SESSION, SESSION), None);
    assert_eq!(training_group(false, GameMode::Explore, 0, SESSION), Some(false));
    assert_eq!(training_group(false, GameMode::Explore, 0, 0), None);
}

/// `GameModeCutscene::Leave` (0x00692450) deactivates `"GameModeCutscene"` from the game mode's slot, slot 0
/// (`InputModes::Deactivate` 0x00890DB0, the CALL at 0x00692685): the cut's skip message is no longer let through.
#[test]
fn leave_0x00692450_deactivates_the_cutscenes_group() {
    let group = mode_group(GameMode::Cutscene, false).unwrap();
    assert_eq!(group, Group::GameModeCutscene);
    assert_eq!(group.name(), "GameModeCutscene");
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, group);
    assert!(modes.allows_text("SkipCutsceneMessage"));
    modes.deactivate(Slot::GameMode, group);
    assert!(!modes.allows_text("SkipCutsceneMessage"));
}

/// `GameModeCutscene::Enter` (0x00692980) activates `"GameModeCutscene"` in the game mode's slot, slot 0
/// (`InputModes::Activate` 0x00890CA0, the CALL at 0x00692C36), in place of the mode before: the skip message goes
/// through and explore's save no longer does.
#[test]
fn enter_0x00692980_activates_the_cutscenes_group_in_place_of_explores() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, mode_group(GameMode::Explore, false).unwrap());
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    modes.activate(Slot::GameMode, mode_group(GameMode::Cutscene, false).unwrap());
    assert!(modes.allows_text("SkipCutsceneMessage"));
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
}
