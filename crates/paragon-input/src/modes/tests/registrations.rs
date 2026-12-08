use super::super::*;
use crate::tables::Rule;

/// `Input::AllowModes` (0x006DC880): the text allowed (0x0088F810) in each group the array names, each found by
/// its name (0x00890C60); every one of them, alone on, lets it through.
#[test]
fn allow_modes_lets_the_text_through_in_every_group_named() {
    let mut modes = InputModes::default();
    let named: Vec<GroupId> = ["A", "B", "C"].iter().map(|n| modes.create(n)).collect();
    for g in &named {
        modes.allow_text(*g, "Text");
    }
    for g in named {
        modes.push(g);
        assert!(modes.allows_text("Text"));
        modes.pop(g);
    }
}

/// `Input::AllowModes` (0x006DC880) touches only the groups the array names.
#[test]
fn allow_modes_leaves_a_group_not_named_without_the_text() {
    let mut modes = InputModes::default();
    let a = modes.create("A");
    let other = modes.create("Other");
    modes.allow_text(a, "Text");
    modes.push(other);
    assert!(!modes.allows_text("Text"));
    modes.pop(other);
    modes.push(a);
    assert!(modes.allows_text("Text"));
}

/// Allowing (0x0088F810) puts the text in a set: the same text allowed twice, and texts allowed in another order,
/// leave the same answers.
#[test]
fn allow_modes_twice_or_in_another_order_leaves_the_same_rules() {
    let mut once = InputModes::default();
    let a = once.create("A");
    once.allow_text(a, "X");
    once.allow_text(a, "Y");
    let mut twice = InputModes::default();
    let b = twice.create("A");
    twice.allow_text(b, "Y");
    twice.allow_text(b, "X");
    twice.allow_text(b, "X");
    once.push(a);
    twice.push(b);
    for text in ["X", "Y", "Z"] {
        assert_eq!(once.allows_text(text), twice.allows_text(text));
    }
    assert!(twice.allows_text("X"));
    assert!(!twice.allows_text("Z"));
}

/// `RegisterInputMessages` (0x006DC900) hands `AllowModes` (0x006DC880) its array of groups for
/// `CursorMovedMessage`: each of them, alone on, lets it through, and a group not in the array does not.
#[test]
fn the_engines_cursor_moved_array_lets_it_through_in_each_group() {
    let mut modes = InputModes::default();
    for group in [
        Group::GameModeCombat,
        Group::GameModeCutscene,
        Group::GameModeDead,
        Group::GameModeDialog,
        Group::GameModeExplore,
        Group::GameModeFixed,
        Group::GameModeFlyCam,
        Group::GameModeGUI,
        Group::GameModeMovie,
        Group::GameModePregame,
        Group::GameModeCharGen,
        Group::GameModeCharGenLevelUp,
        Group::GameModePartyPicker,
    ] {
        modes.activate(Slot::GameMode, group);
        assert!(modes.allows_text("CursorMovedMessage"), "{group:?}");
    }
    for group in [Group::GUITextInput, Group::GUIPopup] {
        modes.deactivate(Slot::GameMode, Group::GameModePartyPicker);
        modes.push(group);
        assert!(modes.allows_text("CursorMovedMessage"), "{group:?}");
        modes.pop(group);
    }
    modes.push(Group::Console);
    assert!(!modes.allows_text("CursorMovedMessage"));
}

/// The 15 groups `RegisterInputMessages` (0x006DC900) hands `AllowInputModes` (0x006DC8C0) at 0x006DE27C.
const CURSOR_POSITION_GROUPS: [Group; 15] = [
    Group::GameModeCombat,
    Group::GameModeCutscene,
    Group::GameModeDead,
    Group::GameModeDialog,
    Group::GameModeExplore,
    Group::GameModeFixed,
    Group::GameModeFlyCam,
    Group::GameModeGUI,
    Group::GameModeMovie,
    Group::GameModePregame,
    Group::GameModeCharGen,
    Group::GameModeCharGenLevelUp,
    Group::GameModePartyPicker,
    Group::GUITextInput,
    Group::GUIPopup,
];

/// `AllowInputModes` (0x006DC8C0): each group named gets the input allowed (0x0088F750), so every rule entry the
/// helper spreads leaves its group, alone on, letting the input through.
#[test]
fn allow_input_modes_lets_the_input_through_in_every_group_named() {
    for (group, rule) in GROUP_RULES {
        let Rule::AllowInput(input) = *rule else { continue };
        let mut modes = InputModes::default();
        modes.push(*group);
        let barred = GROUP_RULES.contains(&(*group, Rule::BarInput(input)));
        assert_eq!(modes.allows_input(input), !barred, "{group:?} {input:?}");
    }
}

/// `AllowInputModes` (0x006DC8C0) touches only the groups the array names: a group outside it, alone on, does
/// not gain the input.
#[test]
fn allow_input_modes_leaves_a_group_not_named_without_the_input() {
    let mut modes = InputModes::default();
    modes.push(Group::ResGraph);
    assert!(!modes.allows_input(NumberedInput::CursorPosition));
    modes.pop(Group::ResGraph);
    modes.push(Group::GUIPopup);
    assert!(modes.allows_input(NumberedInput::CursorPosition));
}

/// The engine's call at 0x006DE27C: input 0x2B, `CursorPosition`, over its 15 groups; each, alone on, lets it
/// through.
#[test]
fn the_engines_cursor_position_array_lets_it_through_in_each_group() {
    assert_eq!(NumberedInput::CursorPosition as u8, 0x2B);
    for group in CURSOR_POSITION_GROUPS {
        assert!(
            GROUP_RULES.contains(&(group, Rule::AllowInput(NumberedInput::CursorPosition))),
            "{group:?}"
        );
        let mut modes = InputModes::default();
        modes.push(group);
        assert!(modes.allows_input(NumberedInput::CursorPosition), "{group:?}");
    }
}

/// Allowing (0x0088F750) puts the input in a set: `GUITextInput` is given `CursorPosition` by the helper and again
/// on its own, `GameModeFlyCam` `FlyCamMoveFast` twice, and each still lets it through once its group is on.
#[test]
fn allow_input_modes_twice_leaves_the_input_allowed() {
    for (group, input) in [
        (Group::GUITextInput, NumberedInput::CursorPosition),
        (Group::GameModeFlyCam, NumberedInput::FlyCamMoveFast),
    ] {
        let rule = (group, Rule::AllowInput(input));
        assert!(
            GROUP_RULES.iter().filter(|r| **r == rule).count() >= 2,
            "{group:?} {input:?}"
        );
        let mut modes = InputModes::default();
        modes.push(group);
        assert!(modes.allows_input(input), "{group:?} {input:?}");
    }
}

// `Input::RegisterInputMessages` (0x006DC900): the engine's groups and their rules.

/// The numbered input of an id (`RegisterInputNames` 0x00895F10), as the exe passes it.
fn input(id: u8) -> NumberedInput {
    NumberedInput::ALL[id as usize]
}

/// The engine's groups with these groups, and only these, on.
fn on(groups: &[Group]) -> InputModes {
    let mut modes = InputModes::default();
    for g in groups {
        modes.push(*g);
    }
    modes
}

/// Exactly these inputs, by id, go through while only the group is on.
fn assert_inputs(group: Group, ids: &[u8]) {
    let modes = on(&[group]);
    for i in NumberedInput::ALL {
        assert_eq!(modes.allows_input(i), ids.contains(&(i as u8)), "{group:?} {i:?}");
    }
}

/// Each text goes through while only the group is on.
fn assert_texts(group: Group, texts: &[&str]) {
    let modes = on(&[group]);
    for t in texts {
        assert!(modes.allows_text(t), "{group:?} {t}");
    }
}

/// Every group is made (DefineGroup 0x00890AE0) under the engine's name; one with no rules lets nothing through.
#[test]
fn register_input_messages_makes_every_group_by_its_engine_name() {
    let modes = InputModes::default();
    for g in Group::ALL {
        assert_eq!(modes.named(g.name()), Some(g.into()), "{g:?}");
    }
    for (name, g) in [
        ("GameModeCharGen_LevelUp", Group::GameModeCharGenLevelUp),
        ("Effect_DisableInput", Group::EffectDisableInput),
        ("Effect_DisableMovement", Group::EffectDisableMovement),
        ("TutorialActive", Group::TutorialActive),
        ("GUIContextCutscene", Group::GUIContextCutscene),
    ] {
        assert_eq!(modes.named(name), Some(g.into()), "{name}");
    }
    for g in [
        Group::TutorialActive,
        Group::GUIContextCutscene,
        Group::CursorLookMode,
        Group::CursorOverGUI,
    ] {
        assert_inputs(g, &[]);
        let modes = on(&[g]);
        for t in ["SaveGameMessage -1 2", "CursorMovedMessage", "OpenConsoleMessage"] {
            assert!(!modes.allows_text(t), "{g:?} {t}");
        }
    }
}

/// DisableAll's bytes +0 and +1 (0x006DC9AA, 0x006DC9E7): pushed, it stops what the explore mode lets through.
#[test]
fn disable_all_bars_every_text_and_input() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    assert!(modes.allows_input(NumberedInput::CursorPosition));
    modes.push(Group::DisableAll);
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
    assert!(!modes.allows_input(NumberedInput::CursorPosition));
    assert!(!modes.allows_input(input(0)));
}

/// Each game mode's own messages (0x006DCA6B to 0x006DE09C).
#[test]
fn each_game_mode_lets_its_own_messages_through() {
    assert_texts(Group::GameModeCutscene, &["SkipCutsceneMessage"]);
    assert_texts(Group::GameModeDead, &["PopGUIScreenMessage"]);
    assert_texts(Group::GameModeDialog, &["SkipDialogMessage"]);
    assert_texts(
        Group::GameModeExplore,
        &["ToggleTacticalCameraMessage", "SaveGameMessage -1 2"],
    );
    assert_texts(
        Group::GameModeGUI,
        &[
            "HideFullScreenGUIMessage",
            "ToggleFullScreenGUIMessage CharacterRecord",
            "ToggleFullScreenGUIMessage Journal",
            "ToggleFullScreenGUIMessage Inventory",
            "ToggleFullScreenGUIMessage Skills",
            "ToggleFullScreenGUIMessage SpellsTalents",
            "ToggleFullScreenGUIMessage Options",
            "ToggleFullScreenGUIMessage Map",
            "ToggleFullScreenGUIMessage WorldMap",
            "ToggleFullScreenGUIMessage Tactics",
            "PopGUIScreenMessage",
            "CycleFullScreenGUIRightMessage",
            "CycleFullScreenGUILeftMessage",
            "ShowAllGuiLabelsMessage 0",
            "ShowAllGuiLabelsMessage 1",
        ],
    );
    assert_texts(Group::GameModeMovie, &["SkipMovieMessage"]);
    assert_texts(Group::GameModePregame, &["PopGUIScreenMessage"]);
    assert_texts(Group::GameModeCharGen, &["CharGenGoBackMessage"]);
    assert_texts(
        Group::GameModeCharGenLevelUp,
        &["CharGenGoBackMessage", "PopGUIScreenMessage"],
    );
    assert_texts(
        Group::GameModePartyPicker,
        &[
            "SelectPartyMemberUnderCursorMessage 0",
            "SelectPartyMemberUnderCursorMessage 1",
        ],
    );
    assert!(on(&[Group::GameModePartyPicker]).allows_input(input(0x4B)));
    let explore = on(&[Group::GameModeExplore]);
    assert!(!explore.allows_text("SkipCutsceneMessage"));
    assert!(!explore.allows_text("SkipDialogMessage"));
    assert!(!on(&[Group::GameModeCutscene]).allows_text("SaveGameMessage -1 2"));
}

/// FlyCam's inputs (0x006DCDAE to 0x006DD415): 0x1A to 0x2A but 0x24, and the 15 groups' four.
#[test]
fn the_fly_camera_takes_its_inputs_but_0x24() {
    let mut ids: Vec<u8> = (0x1A..=0x2A).filter(|i| *i != 0x24).collect();
    ids.extend([0x2B, 0x36, 0x37, 0x38]);
    assert_inputs(Group::GameModeFlyCam, &ids);
}

/// The 15-name arrays (0x006DE0A1 to 0x006DE661): the cursor and GUI cursor texts and inputs 0x2B, 0x36 to 0x38.
#[test]
fn the_fifteen_groups_take_the_cursor_texts_and_inputs() {
    let texts = [
        "CursorMovedMessage",
        "TakeScreenshotMessage",
        "OpenConsoleMessage",
        "GUICursorLeftButtonDownMessage",
        "GUICursorLeftButtonUpMessage",
        "GUICursorLeftButtonDblClickMessage",
        "GUICursorMiddleButtonDownMessage",
        "GUICursorMiddleButtonUpMessage",
        "GUICursorMiddleButtonDblClickMessage",
        "GUICursorRightButtonDownMessage",
        "GUICursorRightButtonUpMessage",
        "GUICursorRightButtonDblClickMessage",
        "GUICursorScrollDownMessage",
        "GUICursorScrollUpMessage",
    ];
    for g in CURSOR_POSITION_GROUPS {
        assert_texts(g, &texts);
        let modes = on(&[g]);
        for id in [0x2B, 0x36, 0x37, 0x38] {
            assert!(modes.allows_input(input(id)), "{g:?} {id:#x}");
        }
    }
}

/// The explore and combat modes' array (0x006E1C85 to 0x006E2F5C): their texts and exactly their inputs.
#[test]
fn explore_and_combat_share_the_play_messages_and_inputs() {
    let mut ids: Vec<u8> = (0..=0x18).collect();
    ids.extend([0x1A, 0x1B, 0x2C, 0x2D, 0x2E, 0x2F, 0x39]);
    ids.extend(0x3D..=0x44);
    ids.extend([0x46, 0x47, 0x48]);
    ids.extend([0x2B, 0x36, 0x37, 0x38]);
    let mut texts = vec![
        "UnpauseMessage".to_string(),
        "ActivateLinearTargetModeMessage".into(),
        "ActivateAnalogTargetModeMessage".into(),
        "DisplayLastFullScreenGUIMessage".into(),
        "SelectNextCharacterMessage".into(),
        "SelectPreviousCharacterMessage".into(),
        "PerformDefaultActionOnTargetMessage".into(),
        "PerformSecondaryActionOnTargetMessage".into(),
        "TeleportPlayerMessage".into(),
        "ToggleFullPartySelectMessage".into(),
        "ToggleHoldPartyMessage".into(),
        "CameraZoomInMessage".into(),
        "CameraZoomOutMessage".into(),
        "UserTogglePauseMessage".into(),
        "ToggleFullScreenGUIMessage MainMenu".into(),
        "ToggleFullScreenGUIMessage Tactics".into(),
        "ToggleMainInterfaceMessage".into(),
        "ToggleRunWalkMessage".into(),
        "EnableObjectGlowMessage".into(),
        "DisableObjectGlowMessage".into(),
        "LoadGameMessage -1 2".into(),
        "InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet".into(),
    ];
    for a in 0..4 {
        for b in 0..2 {
            texts.push(format!("SelectPartyMemberIndexMessage {a} {b}"));
        }
    }
    for slot in 0..=10 {
        texts.push(format!(
            "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot {slot}"
        ));
    }
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    for g in [Group::GameModeExplore, Group::GameModeCombat] {
        assert_inputs(g, &ids);
        assert_texts(g, &texts);
    }
    assert!(!on(&[Group::GameModeCombat]).allows_text("SaveGameMessage -1 2"));
}

/// MapInputs' byte +0x2C (0x0088E690 with 1, at 0x006DE6DA): every text, no input.
#[test]
fn map_inputs_lets_every_text_through() {
    let modes = on(&[Group::MapInputs]);
    assert!(modes.allows_text("A text no rule names"));
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    assert_inputs(Group::MapInputs, &[]);
}

/// The cursor groups (0x006DE6F2 to 0x006E0133): exactly their inputs, and their texts.
#[test]
fn the_cursor_groups_take_their_inputs_and_texts() {
    let act = [
        "PerformPrimaryActionOnTargetUnderCursorMessage",
        "PerformSecondaryActionOnTargetUnderCursorMessage",
        "CenterOnMainPartyMemberMessage",
    ];
    let party = [
        "SelectPartyMemberUnderCursorMessage 0",
        "SelectPartyMemberUnderCursorMessage 1",
        "CenterOnObjectUnderCursorMessage",
    ];
    let walk = [
        "PreMoveCharacterToLocationMessage",
        "MoveCharacterToLocationMessage",
        "CenterOnMainPartyMemberMessage",
    ];
    for g in [
        Group::CursorOverFriendlyNPC,
        Group::CursorOverHostileNPC,
        Group::CursorOverPartyMember,
        Group::CursorOverUsableObject,
    ] {
        assert_inputs(g, &[0x30, 0x31, 0x4B, 0x49, 0x32]);
        assert_texts(g, &act);
    }
    assert_texts(Group::CursorOverHostileNPC, &["SelectHostileUnderCursorMessage"]);
    assert_inputs(Group::CursorOverPortrait, &[0x4B, 0x49, 0x32]);
    assert_texts(Group::CursorOverPortrait, &act);
    assert_texts(Group::CursorOverPortrait, &party);
    assert_texts(Group::CursorOverPartyMember, &party);
    for g in [Group::CursorOverStaticGeometry, Group::CursorOverNull] {
        assert_inputs(g, &[0x30, 0x31, 0x4B]);
        assert_texts(g, &walk);
    }
    assert_inputs(Group::DragSelectMode, &[0x30, 0x31, 0x4B]);
    assert!(!on(&[Group::CursorOverFriendlyNPC]).allows_text("SelectHostileUnderCursorMessage"));
    assert!(!on(&[Group::CursorOverNull]).allows_text("PerformPrimaryActionOnTargetUnderCursorMessage"));
}

/// The targeting groups (0x006E0146 to 0x006E0612): their inputs and texts, and the main menu's toggle barred
/// (0x0088F860) over the explore mode's allowing it.
#[test]
fn the_targeting_groups_cancel_and_bar_the_main_menu() {
    assert_inputs(Group::TargetingModeOverValidTarget, &[0x4A]);
    assert_texts(
        Group::TargetingModeOverValidTarget,
        &[
            "PerformAbilityOnTargetUnderCursorMessage",
            "PerformAbilityOnSelectedTargetMessage",
            "CancelAbilityTargetingMessage",
        ],
    );
    for g in [
        Group::TargetingModeOverValidTarget,
        Group::TargetingModeOverInvalidTarget,
        Group::TargetingModeOverGUI,
    ] {
        assert_texts(g, &["CancelAbilityTargetingMessage"]);
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_text("ToggleFullScreenGUIMessage MainMenu"));
        modes.push(g);
        assert!(!modes.allows_text("ToggleFullScreenGUIMessage MainMenu"), "{g:?}");
    }
    assert_inputs(Group::TargetingModeOverInvalidTarget, &[]);
}

/// The effects' bars (0x006E0617 to 0x006E1550) beat another group's allowing (AllowsInput 0x0088EDE0).
#[test]
fn the_effects_bar_over_what_other_groups_allow() {
    let barred = [
        "DropItemMessage",
        "EquipItemMessage",
        "PerformAbilityMessage",
        "PerformAbilityOnPlayerMessage",
        "PerformAbilityOnSelectedTargetMessage",
        "PerformAbilityOnTargetUnderCursorMessage",
        "PerformDefaultActionOnTargetMessage",
        "PerformSecondaryActionOnTargetMessage",
        "RequestTargetMessage",
        "SelectNextCreatureTargetMessage",
        "SelectNextHostileTargetMessage",
        "SelectNextUsableObjectMessage",
        "SelectPreviousCreatureTargetMessage",
        "SelectPreviousHostileTargetMessage",
        "SelectPreviousUsableObjectMessage",
        "SwitchWeaponSetMessage",
        "SwitchWeaponSetNowMessage",
        "UnequipItemMessage",
    ];
    let input_off = on(&[Group::MapInputs, Group::EffectDisableInput]);
    for t in barred {
        assert!(!input_off.allows_text(t), "{t}");
    }
    assert!(input_off.allows_text("SaveGameMessage -1 2"));
    let movement_off = on(&[Group::MapInputs, Group::EffectDisableMovement]);
    for t in barred {
        assert!(movement_off.allows_text(t), "{t}");
    }
    let allowing = [
        Group::GameModeExplore,
        Group::CursorOverFriendlyNPC,
        Group::TargetingModeOverValidTarget,
    ];
    let without = on(&allowing);
    for id in [0, 1, 2, 3, 4, 5, 6, 0x32, 0x4A] {
        assert!(without.allows_input(input(id)), "{id:#x}");
    }
    for (effect, ids) in [
        (Group::EffectDisableInput, &[0, 1, 2, 3, 4, 5, 6, 0x32, 0x4A][..]),
        (Group::EffectDisableMovement, &[0, 1, 2, 3, 4, 5, 6][..]),
    ] {
        let mut with = allowing.to_vec();
        with.push(effect);
        let modes = on(&with);
        for i in NumberedInput::ALL {
            let expected = without.allows_input(i) && !ids.contains(&(i as u8));
            assert_eq!(modes.allows_input(i), expected, "{effect:?} {i:?}");
        }
    }
}

/// The groups that allow the input (0x0088F750), by the rules `RegisterInputMessages` (0x006DC900) gives.
fn allowing(input: NumberedInput) -> Vec<Group> {
    GROUP_RULES
        .iter()
        .filter(|(_, r)| *r == Rule::AllowInput(input))
        .map(|(g, _)| *g)
        .collect()
}

/// `BarInput` (0x0088F7B0) puts the input in the group's barred map (+0x18), which `BarsInput` (0x0088EC40) reads
/// before any allowing: with the group on, the input is stopped though every group that allows it is on too.
#[test]
fn bar_input_0x0088f7b0_stops_the_input_over_every_group_allowing_it() {
    let mut barred = 0;
    for (group, rule) in GROUP_RULES {
        let Rule::BarInput(input) = *rule else { continue };
        barred += 1;
        let allowers = allowing(input);
        assert!(!allowers.is_empty(), "{input:?}");
        let without = on(&allowers);
        assert!(without.allows_input(input), "{group:?} {input:?}");
        let mut with = allowers;
        with.push(*group);
        assert!(!on(&with).allows_input(input), "{group:?} {input:?}");
    }
    assert!(barred > 0);
}

/// Barring is membership, not a count: the insert (0x00842950) leaves a key already there as it was. Both effect
/// groups bar `MoveCharacterForward`; with both on, taking either off leaves it barred, and taking both off lets
/// the explore mode's allowing through again.
#[test]
fn bar_input_0x0088f7b0_barred_once_or_twice_is_barred_the_same() {
    let input = NumberedInput::MoveCharacterForward;
    for g in [Group::EffectDisableInput, Group::EffectDisableMovement] {
        assert_eq!(
            GROUP_RULES.iter().filter(|r| **r == (g, Rule::BarInput(input))).count(),
            1,
            "{g:?}"
        );
    }
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    modes.push(Group::EffectDisableInput);
    modes.push(Group::EffectDisableMovement);
    assert!(!modes.allows_input(input));
    modes.pop(Group::EffectDisableInput);
    assert!(!modes.allows_input(input));
    modes.push(Group::EffectDisableInput);
    modes.pop(Group::EffectDisableMovement);
    assert!(!modes.allows_input(input));
    modes.pop(Group::EffectDisableInput);
    assert!(modes.allows_input(input));
}

/// `BarInput` (0x0088F7B0) touches only the barred map: the group's allowed map (+4) and its byte +1 are left as
/// they were, so with the explore mode on, a barring group without byte +1 changes only the inputs it bars.
#[test]
fn bar_input_0x0088f7b0_leaves_the_groups_other_inputs() {
    for group in Group::ALL {
        let bars: Vec<NumberedInput> = GROUP_RULES
            .iter()
            .filter_map(|(g, r)| match r {
                Rule::BarInput(i) if *g == group => Some(*i),
                _ => None,
            })
            .collect();
        if bars.is_empty() || GROUP_RULES.contains(&(group, Rule::BarOtherInputs)) {
            continue;
        }
        let without = on(&[Group::GameModeExplore]);
        let with = on(&[Group::GameModeExplore, group]);
        for i in NumberedInput::ALL {
            let expected = !bars.contains(&i) && (without.allows_input(i) || allowing(i).contains(&group));
            assert_eq!(with.allows_input(i), expected, "{group:?} {i:?}");
        }
    }
}

/// PostCutsceneInputFilter bars the main menu's toggle (made from a narrow string, 0x006E1598);
/// TrainingTutorialMode bars the quicksave.
#[test]
fn the_post_cutscene_and_training_filters_bar_their_text() {
    for (g, text) in [
        (Group::PostCutsceneInputFilter, "ToggleFullScreenGUIMessage MainMenu"),
        (Group::TrainingTutorialMode, "SaveGameMessage -1 2"),
    ] {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_text(text));
        modes.push(g);
        assert!(!modes.allows_text(text), "{g:?}");
        assert!(modes.allows_text("ToggleTacticalCameraMessage"), "{g:?}");
    }
}

/// ResGraph's pages; Console's bytes +0 and +1 with input 0x2B alone allowed (0x006E1758 to 0x006E187A).
#[test]
fn res_graph_pages_and_the_console_takes_only_the_cursor() {
    assert_texts(Group::ResGraph, &["NextPageMessage", "PrevPageMessage"]);
    assert_inputs(Group::Console, &[0x2B]);
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    modes.push(Group::Console);
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
    assert!(!modes.allows_input(input(0)));
    assert!(modes.allows_input(NumberedInput::CursorPosition));
}

/// GUITextInput and GUIPopup set byte +0 only (0x006E1B17, 0x006E1C76): over the explore mode they stop its texts
/// but not its inputs, and keep the 15-name arrays' rules though defined after them (0x00890B35).
#[test]
fn text_input_and_popup_bar_other_texts_but_not_inputs() {
    for g in [Group::GUITextInput, Group::GUIPopup] {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.push(g);
        assert!(!modes.allows_text("SaveGameMessage -1 2"), "{g:?}");
        assert!(modes.allows_text("CursorMovedMessage"), "{g:?}");
        assert!(modes.allows_text("OpenConsoleMessage"), "{g:?}");
        assert!(modes.allows_input(input(0)), "{g:?}");
        assert!(modes.allows_input(NumberedInput::CursorPosition), "{g:?}");
    }
}
