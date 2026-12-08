use super::*;

/// `RegisterActions` adds its 53 actions in this order (the `AddAction` calls 0x006E313E to 0x006E4610).
#[test]
fn register_actions_0x006e30d0_adds_the_53_actions_in_order() {
    let names: Vec<&str> = Action::ALL.iter().map(|a| a.name()).collect();
    let expected = [
        "SelectPartyMember1",
        "SelectPartyMember2",
        "SelectPartyMember3",
        "SelectPartyMember4",
        "SelectPartyMember1Inclusive",
        "SelectPartyMember2Inclusive",
        "SelectPartyMember3Inclusive",
        "SelectPartyMember4Inclusive",
        "ToggleFullPartySelect",
        "SwapWeaponSets",
        "ToggleCharacterRecord",
        "ToggleJournal",
        "ToggleInventory",
        "ToggleSkills",
        "ToggleSpellsTalents",
        "ToggleMap",
        "ToggleWorldMap",
        "ToggleMainMenu",
        "ToggleTactics",
        "TogglePause",
        "QuickSave",
        "QuickLoad",
        "HighlightObjects",
        "ActivateQuickslot1",
        "ActivateQuickslot2",
        "ActivateQuickslot3",
        "ActivateQuickslot4",
        "ActivateQuickslot5",
        "ActivateQuickslot6",
        "ActivateQuickslot7",
        "ActivateQuickslot8",
        "ActivateQuickslot9",
        "ActivateQuickslot10",
        "Screenshot",
        "OpenConsole",
        "HideMainInterface",
        "PanCameraUp",
        "PanCameraDown",
        "PanCameraLeft",
        "PanCameraRight",
        "RunCharacterForward",
        "RunCharacterBackward",
        "RunCharacterLeft",
        "RunCharacterRight",
        "ToggleRunWalk",
        "MoveCameraLeft",
        "MoveCameraRight",
        "PanCamera",
        "ZoomIn",
        "ZoomOut",
        "PerformPrimaryAction",
        "PerformSecondaryAction",
        "ToggleHoldParty",
    ];
    assert_eq!(names, expected);
}

/// The `LocString` ids pushed before each `AddAction` (0x006E3114 on); the console and the two perform actions take
/// the empty `LocString` (0x004D1BD0 at 0x006E3E8E, 0x006E451D, 0x006E4587).
#[test]
fn register_actions_0x006e30d0_gives_each_action_its_description() {
    let d = |a: Action| a.description();
    assert_eq!(d(Action::SelectPartyMember1), Some(0x5B22A));
    assert_eq!(d(Action::SelectPartyMember4), Some(0x5B22D));
    assert_eq!(d(Action::SelectPartyMember1Inclusive), Some(0x5B660));
    assert_eq!(d(Action::SelectPartyMember4Inclusive), Some(0x5B663));
    assert_eq!(d(Action::ToggleFullPartySelect), Some(0x5B22E));
    assert_eq!(d(Action::ToggleSpellsTalents), Some(0x5B234));
    assert_eq!(d(Action::ToggleMap), Some(0x5B236), "0x5B235 is passed over");
    assert_eq!(d(Action::Screenshot), Some(0x5B248));
    assert_eq!(d(Action::HideMainInterface), Some(0x5B249));
    assert_eq!(d(Action::RunCharacterRight), Some(0x5B251));
    assert_eq!(d(Action::ToggleRunWalk), Some(0x5F696));
    assert_eq!(d(Action::MoveCameraLeft), Some(0x5B252));
    assert_eq!(d(Action::MoveCameraRight), Some(0x5B253));
    assert_eq!(d(Action::PanCamera), Some(0x5B254));
    assert_eq!(d(Action::ZoomIn), Some(0x5BF12));
    assert_eq!(d(Action::ZoomOut), Some(0x5BF13));
    assert_eq!(d(Action::ToggleHoldParty), Some(0x5D828));
    assert_eq!(d(Action::OpenConsole), None);
    assert_eq!(d(Action::PerformPrimaryAction), None);
    assert_eq!(d(Action::PerformSecondaryAction), None);
    // From ToggleMap to Screenshot the ids run on by one.
    let run: Vec<_> = Action::ALL[15..34].iter().map(|a| a.description()).collect();
    let expected: Vec<_> = (0x5B236..=0x5B248).map(Some).collect();
    assert_eq!(run, expected);
}

/// `AddAction` (0x00894530): a name already in the name map is not added again (0x00894572 `JNZ 0x00894615`), so
/// each action is in the table once.
#[test]
fn add_action_0x00894530_registers_each_name_once() {
    for (i, a) in Action::ALL.iter().enumerate() {
        for b in &Action::ALL[i + 1..] {
            assert_ne!(a.name(), b.name());
            assert_ne!(a, b);
        }
    }
}

/// `AddAction` (0x00894530): each new action is pushed at the vector's end (0x008945C9), so the table runs in the
/// order `RegisterActions` adds them: the first added first, the last last, ZoomIn (0x006E444A) before ZoomOut
/// (0x006E44B9).
#[test]
fn add_action_0x00894530_appends_each_action_in_the_order_added() {
    assert_eq!(Action::ALL.len(), 53);
    assert_eq!(Action::ALL[0], Action::SelectPartyMember1);
    assert_eq!(Action::ALL[52], Action::ToggleHoldParty);
    let at = |a: Action| Action::ALL.iter().position(|x| *x == a).unwrap();
    assert!(at(Action::ZoomIn) < at(Action::ZoomOut));
    assert!(at(Action::PerformPrimaryAction) < at(Action::PerformSecondaryAction));
}

/// `AddAction`'s third argument is 1 for ZoomIn and ZoomOut only (0x006E444A, 0x006E44B9), its fourth 1 for the two
/// perform actions only (0x006E4522, 0x006E458C). `AddAction` (0x00894530) builds the new action with its arguments
/// as given (`GroupedInputs::GroupedInputs` 0x00894140, CALL at 0x008945A7): its description and its two flags are
/// those its `RegisterActions` call passes.
#[test]
fn register_actions_0x006e30d0_sets_the_action_flags() {
    assert_eq!(Action::ZoomIn.description(), Some(0x5BF12));
    assert_eq!(Action::PerformPrimaryAction.description(), None);
    for a in Action::ALL {
        let any = matches!(a, Action::ZoomIn | Action::ZoomOut);
        let in_code = matches!(a, Action::PerformPrimaryAction | Action::PerformSecondaryAction);
        assert_eq!(a.flags(), (any, in_code), "{}", a.name());
    }
}
