use super::*;
use crate::input::modes::Slot;
use crate::world::World;

/// Fixture: a tutorial session's number.
const SESSION: i32 = 3;

/// Each game mode's group, the one its enter activates in slot 0 (0x00890CA0) and its leave deactivates from it
/// (0x00890DB0), by its name:
/// - `GameModePartyPicker::Enter` (0x0076CF40, Activate at 0x0076CF9C) and `Leave` (0x0076BEC0, Deactivate at
///   0x0076C12D): "GameModePartyPicker" (0x00B12F6C); once the mode has switched away, the group in force is the
///   next mode's, never the picker's.
/// - `GameModePregame::Enter` (0x0064CB50, at 0x0064CBDA): "GameModePregame" (0x00B06C18), with or without a
///   level-up byte.
/// - `GameModeCombat::Enter` (0x0076E5B0) replaces the explore group with "GameModeCombat".
/// - `GameModeGUI::Enter` (0x007187D0, at 0x00718847 in slot 0, 0x00718838) and `Leave` (0x007188C0, at
///   0x00718916): "GameModeGUI" (0x00B133C0), whether or not a level-up is under way.
/// - `GameModeFlyCam::Leave` (0x0076D560, at 0x0076D5AF from slot 0, 0x0076D59A): "GameModeFlyCam" (0x00B133D8),
///   leaving that slot empty.
/// - `GameModeExplore::Enter` (0x0070E820, `Activate("GameModeExplore")` at 0x0070E8C8): the explore mode's group.
/// - `GameModeDead::Leave` (0x0076E2D0, at 0x0076E347 from slot 0): "GameModeDead" (0x00B134E4), the dead mode's
///   group leaving the game mode's slot.
#[test]
fn each_game_modes_group_is_activated_and_deactivated_by_its_name() {
    for (mode, name) in [
        (GameMode::PartyPicker, "GameModePartyPicker"),
        (GameMode::Pregame, "GameModePregame"),
        (GameMode::Gui, "GameModeGUI"),
        (GameMode::FlyCam, "GameModeFlyCam"),
        (GameMode::Explore, "GameModeExplore"),
        (GameMode::Combat, "GameModeCombat"),
        (GameMode::Dead, "GameModeDead"),
    ] {
        for level_up in [false, true] {
            let mut w = World::default();
            w.interface_mut().chargen.level_up = level_up;
            w.switch_input_mode(GameMode::Explore, GameMode::Loading);
            w.switch_input_mode(GameMode::Loading, mode);
            let expected = w.input().modes.named(name).expect("registered game mode");
            assert_eq!(
                w.input().modes.slot(Slot::GameMode),
                Some(expected),
                "{mode:?} {level_up}"
            );
            w.switch_input_mode(mode, GameMode::Loading);
            assert_eq!(w.input().modes.slot(Slot::GameMode), None, "{mode:?} {level_up}");
        }
    }
    // GameModeDialog::BeginConversation (0x006913E0) activates this group on the first line.
    for level_up in [false, true] {
        assert_eq!(mode_group(GameMode::Dialog, level_up), Some(Group::GameModeDialog));
    }
}

/// Deactivate (0x00890DB0) leaves both a different game mode group
/// and the interface's group alone on FlyCam or Dead leave.
#[test]
fn a_game_modes_leave_keeps_another_group_in_the_slot() {
    for (mode, group) in [
        (GameMode::FlyCam, Group::GameModeFlyCam),
        (GameMode::Dead, Group::GameModeDead),
    ] {
        let mut w = World::default();
        w.input_mut().modes.activate(Slot::Interface, group);
        w.switch_input_mode(mode, GameMode::Loading);
        assert_eq!(
            w.input().modes.slot(Slot::GameMode),
            Some(Group::GameModeExplore.into())
        );
        assert_eq!(w.input().modes.slot(Slot::Interface), Some(group.into()));
    }
}

/// SetTrainingMode (0x00692E90) pushes a new session in explore or combat,
/// and pops a session when it ends. Explore's Enter (0x0070E820) also pushes
/// the group for an existing session.
#[test]
fn training_group_tracks_sessions_and_explore_or_combat_entry() {
    for (entered, mode, training, was, expected) in [
        (true, GameMode::Explore, SESSION, SESSION, Some(true)),
        (true, GameMode::Combat, SESSION, SESSION, Some(true)),
        (true, GameMode::Explore, 0, 0, None),
        (true, GameMode::Dialog, SESSION, SESSION, None),
        (false, GameMode::Explore, SESSION, 0, Some(true)),
        (false, GameMode::Combat, SESSION, 0, Some(true)),
        (false, GameMode::Dialog, SESSION, 0, None),
        (false, GameMode::Explore, SESSION, SESSION, None),
        (false, GameMode::Explore, 0, SESSION, Some(false)),
        (false, GameMode::Explore, 0, 0, None),
    ] {
        assert_eq!(
            training_group(entered, mode, training, was),
            expected,
            "{entered} {mode:?} {training} {was}"
        );
    }
}

/// GameModeCutscene::Enter (0x00692980) replaces explore's group.
/// Leave (0x00692450) deactivates the group and removes the skip command.
#[test]
fn cutscene_skip_is_available_only_during_the_cutscene() {
    let mut w = World::default();
    assert!(w.input().modes.allows_text("SaveGameMessage -1 2"));
    w.switch_input_mode(GameMode::Explore, GameMode::Cutscene);
    let group = w.input().modes.named("GameModeCutscene").unwrap();
    assert_eq!(w.input().modes.slot(Slot::GameMode), Some(group));
    assert!(w.input().modes.allows_text("SkipCutsceneMessage"));
    assert!(!w.input().modes.allows_text("SaveGameMessage -1 2"));
    w.switch_input_mode(GameMode::Cutscene, GameMode::Loading);
    assert!(!w.input().modes.allows_text("SkipCutsceneMessage"));
}
