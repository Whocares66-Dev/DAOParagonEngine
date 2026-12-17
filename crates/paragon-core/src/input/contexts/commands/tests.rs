use super::*;

/// 0x0051C3E9 sets the named group's byte +0: once it is on, the texts it allows still pass and every other text is
/// barred, even one another group on allows.
#[test]
fn block_game_messages_by_default_bars_every_text_the_group_does_not_allow() {
    let mut modes = InputModes::default();
    let a = modes.create("A");
    let b = modes.create("B");
    modes.allow_text(a, "X");
    modes.allow_text(b, "Y");
    modes.push(a);
    modes.push(b);
    assert!(modes.allows_text("X"));
    assert!(modes.allows_text("Y"));
    let modes = run(modes, &[("BlockGameMessagesByDefault", "A")]);
    assert!(modes.allows_text("X"));
    assert!(!modes.allows_text("Y"));
}

/// `InputModes::Group` (0x00890C60) ends in the map's `operator[]` (0x008909D0, the insert 0x00890A3F to
/// 0x00890A73): a name no group has is made, empty, with the byte set, so it bars every text once it is on.
#[test]
fn block_game_messages_by_default_makes_a_group_no_name_has() {
    let mut modes = InputModes::default();
    let b = modes.create("B");
    modes.allow_text(b, "Y");
    modes.push(b);
    let mut modes = run(modes, &[("BlockGameMessagesByDefault", "New")]);
    let new = modes.named("New").expect("the group is made");
    // Made, not put on.
    assert!(modes.allows_text("Y"));
    modes.push(new);
    assert!(!modes.allows_text("Y"));
}

/// Only byte +0 is written: the group's allowed and barred texts, the other groups' rules and which groups are on
/// stay as they were (a group not on still bars nothing).
#[test]
fn block_game_messages_by_default_keeps_the_other_rules_and_what_is_on() {
    let mut modes = InputModes::default();
    let a = modes.create("A");
    let b = modes.create("B");
    modes.allow_text(a, "X");
    modes.allow_text(a, "Z");
    modes.bar_text(a, "Z");
    modes.allow_text(b, "Y");
    modes.push(b);
    let mut modes = run(modes, &[("BlockGameMessagesByDefault", "A")]);
    assert_eq!(modes.named("A"), Some(a));
    // "A" is not on, and "B" bars no more than before.
    assert!(modes.allows_text("Y"));
    assert!(!modes.allows_text("W"));
    modes.pop(b);
    assert!(!modes.allows_text("Y"));
    modes.push(a);
    assert!(modes.allows_text("X"));
    assert!(!modes.allows_text("Z"));
}

/// The input's groups after the movies' commands.
fn run(mut modes: InputModes, commands: &[(&str, &str)]) -> InputModes {
    for (name, args) in commands {
        super::apply(
            &mut modes,
            ContextCommand::parse(name, args).expect("a context command"),
        );
    }
    modes
}

const MENU_ON: [(&str, &str); 3] = [
    ("CreateContext", "MenuContext"),
    ("EnableGameMessage", "MenuContext OpenMenuMessage"),
    ("ActivateContext", "MenuContext"),
];

/// ActivateContext (0x0051C000) pushes into the set (0x00890D40), once per group.
/// DeactivateContext (0x0051C090) removes it from the set only (0x0088F8B0).
/// PushContext (0x005205A0) and PopContext (0x0051FA40) use the interface slot.
#[test]
fn activation_and_deactivation_respect_the_set_and_the_interface_slot() {
    for (commands, pushed, allowed) in [
        (&["ActivateContext"][..], true, true),
        (&["ActivateContext", "DeactivateContext"], false, false),
        (
            &["ActivateContext", "ActivateContext", "DeactivateContext"],
            false,
            false,
        ),
        (&["PushContext", "DeactivateContext"], false, true),
        (&["PushContext", "ActivateContext", "PopContext"], false, false),
    ] {
        let mut modes = run(InputModes::default(), &MENU_ON[..2]);
        for &command in commands {
            modes = run(modes, &[(command, "MenuContext")]);
        }
        let menu = modes.named("MenuContext").unwrap();
        assert_eq!(modes.is_pushed(menu), pushed, "{commands:?}");
        assert_eq!(modes.allows_text("OpenMenuMessage"), allowed, "{commands:?}");
    }
}

/// Push (0x00890D40) and Pop (0x0088F8B0) require an exact name and never create a group.
#[test]
fn activation_and_deactivation_skip_unknown_names_and_prefixes() {
    for command in ["ActivateContext", "DeactivateContext"] {
        let modes = run(InputModes::default(), &[(command, "MenuContext")]);
        assert_eq!(modes.named("MenuContext"), None);
        assert!(!modes.allows_text("OpenMenuMessage"));
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
        assert!(!modes.allows_input(crate::input::tables::NumberedInput::MoveCharacterForward));
        for name in ["PopupContext", "MenuContex"] {
            let modes = run(run(InputModes::default(), &MENU_ON), &[(command, name)]);
            assert_eq!(modes.named(name), None);
            assert!(modes.is_pushed(modes.named("MenuContext").unwrap()));
            assert!(modes.allows_text("OpenMenuMessage"));
        }
    }
}

/// Pop (0x0088F8B0) does nothing for a known group outside the set.
#[test]
fn deactivating_an_inactive_group_leaves_the_active_group_alone() {
    let modes = run(
        run(InputModes::default(), &MENU_ON),
        &[
            ("CreateContext", "PopupContext"),
            ("EnableGameMessage", "PopupContext ClosePopupMessage"),
            ("DeactivateContext", "PopupContext"),
        ],
    );
    assert!(modes.allows_text("OpenMenuMessage"));
    assert!(!modes.allows_text("ClosePopupMessage"));
}

#[test]
fn enable_game_message_lets_the_text_through_its_group() {
    let modes = run(
        InputModes::default(),
        &[
            ("CreateContext", "MenuContext"),
            ("EnableGameMessage", "MenuContext SelectResponseMessage 3"),
            ("ActivateContext", "MenuContext"),
        ],
    );
    assert!(modes.allows_text("SelectResponseMessage 3"));
    assert!(!modes.allows_text("SelectResponseMessage 4"));
}

/// EnableGameMessage (0x0051C1B0) and BlockGameMessage (0x0051C2A0) split at the
/// first space, keeping the remaining whitespace. With no space, npos + 1 wraps to zero.
#[test]
fn message_commands_split_once_without_trimming() {
    for (args, group, text) in [
        (
            "MenuContext SelectResponseMessage 3",
            "MenuContext",
            "SelectResponseMessage 3",
        ),
        ("MenuContext  OpenMenuMessage ", "MenuContext", " OpenMenuMessage "),
        (" MenuContext OpenMenuMessage", "", "MenuContext OpenMenuMessage"),
        ("OpenMenuMessage", "OpenMenuMessage", "OpenMenuMessage"),
    ] {
        assert_eq!(
            ContextCommand::parse("EnableGameMessage", args),
            Some(ContextCommand::Enable(group.into(), text.into())),
            "{args:?}"
        );
        assert_eq!(
            ContextCommand::parse("BlockGameMessage", args),
            Some(ContextCommand::Block(group.into(), text.into())),
            "{args:?}"
        );
    }
}

/// InputModes::Group (0x00890C60) creates the group, but its rules only
/// apply after activation. Without a space the message itself is the group.
#[test]
fn message_commands_create_an_inactive_group() {
    for (args, group) in [
        ("PopupContext OpenMenuMessage", "PopupContext"),
        ("OpenMenuMessage", "OpenMenuMessage"),
    ] {
        for (command, blocked) in [("EnableGameMessage", false), ("BlockGameMessage", true)] {
            let mut modes = InputModes::default();
            if blocked {
                modes = run(modes, &MENU_ON);
            }
            let modes = run(modes, &[(command, args)]);
            assert!(modes.named(group).is_some(), "{command} {args}");
            assert_eq!(modes.allows_text("OpenMenuMessage"), blocked, "{command} {args}");
            let modes = run(modes, &[("ActivateContext", group)]);
            assert_eq!(modes.allows_text("OpenMenuMessage"), !blocked, "{command} {args}");
        }
    }
}

#[test]
fn enable_game_message_again_keeps_the_groups_rules() {
    let modes = run(
        InputModes::default(),
        &[
            ("CreateContext", "MenuContext"),
            ("EnableGameMessage", "MenuContext OpenMenuMessage"),
            ("EnableGameMessage", "MenuContext CloseMenuMessage"),
            ("EnableGameMessage", "MenuContext OpenMenuMessage"),
            ("ActivateContext", "MenuContext"),
        ],
    );
    assert!(modes.allows_text("OpenMenuMessage"));
    assert!(modes.allows_text("CloseMenuMessage"));
}

/// AllowsText (0x0088F430) checks bars even after finding a group that allows
/// the message. Deactivating the blocking group restores the message.
#[test]
fn block_game_message_stops_the_text_another_group_allows_in_either_order() {
    for (first, second, first_allows) in [
        ("MenuContext", "PopupContext", true),
        ("PopupContext", "MenuContext", false),
    ] {
        let modes = run(InputModes::default(), &MENU_ON[..2]);
        let modes = run(
            modes,
            &[
                ("CreateContext", "PopupContext"),
                ("BlockGameMessage", "PopupContext OpenMenuMessage"),
            ],
        );
        assert!(!modes.allows_text("OpenMenuMessage"));
        let modes = run(modes, &[("ActivateContext", first)]);
        assert_eq!(modes.allows_text("OpenMenuMessage"), first_allows);
        let modes = run(modes, &[("ActivateContext", second)]);
        assert!(!modes.allows_text("OpenMenuMessage"));
        let modes = run(modes, &[("DeactivateContext", "PopupContext")]);
        assert!(modes.allows_text("OpenMenuMessage"));
    }
}

#[test]
fn block_game_message_again_keeps_the_texts_the_group_stops() {
    let mut commands = MENU_ON.to_vec();
    commands.push(("EnableGameMessage", "MenuContext CloseMenuMessage"));
    commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
    commands.push(("BlockGameMessage", "PopupContext CloseMenuMessage"));
    commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
    commands.push(("ActivateContext", "PopupContext"));
    let modes = run(InputModes::default(), &commands);
    assert!(!modes.allows_text("OpenMenuMessage"));
    assert!(!modes.allows_text("CloseMenuMessage"));
}

/// A text `GUITextInput` allows (tables.rs's rules), so whether the group is on can be read through the gate.
const TEXT_INPUT_TEXT: &str = "CursorMovedMessage";

/// GuiExternal::FilterKeyboardInput (0x0051C760) accepts exactly one argument.
/// SetKeyboardFilter (0x005110F0) saves it and pushes GUITextInput for a nonempty
/// string or pops it for an empty string. A second push does not stack.
#[test]
fn keyboard_filter_follows_the_last_single_argument() {
    let mut modes = InputModes::default();
    assert!(!modes.allows_text(TEXT_INPUT_TEXT));
    for (count, text, stored, active) in [
        (1, "<>:\"/\\|?* ", Some("<>:\"/\\|?* "), true),
        (1, "", Some(""), false),
        (1, "abc", Some("abc"), true),
        (2, "", None, true),
        (1, "xyz", Some("xyz"), true),
        (1, "", Some(""), false),
    ] {
        let result = filter_keyboard_input(count, text);
        assert_eq!(result.as_ref().map(|(s, _)| s.as_str()), stored);
        if let Some((_, command)) = result {
            super::apply(&mut modes, command);
        }
        assert_eq!(modes.allows_text(TEXT_INPUT_TEXT), active, "{count} {text:?}");
        assert_eq!(modes.is_pushed(Group::GUITextInput), active, "{count} {text:?}");
    }
    let mut modes = run(modes, &MENU_ON);
    let (_, command) = filter_keyboard_input(1, "").unwrap();
    super::apply(&mut modes, command);
    assert!(modes.allows_text("OpenMenuMessage"));
    assert!(!modes.allows_text(TEXT_INPUT_TEXT));
}

/// JNZ 0x0051C798: with any other argument count there is no filter or group command.
#[test]
fn filter_keyboard_input_with_other_than_one_argument_changes_nothing() {
    for count in [0, 2, 3] {
        assert_eq!(filter_keyboard_input(count, "abc"), None);
        assert_eq!(filter_keyboard_input(count, ""), None);
    }
}
