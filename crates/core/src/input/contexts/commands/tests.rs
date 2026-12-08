use super::*;

/// The movies' commands applied to the gate as the app's interface system applies them at a frame's start.
fn apply(mut modes: InputModes, commands: Vec<ContextCommand>) -> InputModes {
    for command in commands {
        super::apply(&mut modes, command);
    }
    modes
}

fn block_by_default(name: &str) -> ContextCommand {
    ContextCommand::parse("BlockGameMessagesByDefault", name).unwrap()
}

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
    let modes = apply(modes, vec![block_by_default("A")]);
    assert!(modes.allows_text("X"));
    assert!(!modes.allows_text("Y"));
}

/// `InputModes::Group` (0x00890C60) ends in the map's `operator[]` (0x008909D0, the insert 0x00890A3F to
/// 0x00890A73): a name no group has is made, empty, with the byte set, so it bars every text once it is on.
#[test]
fn block_game_messages_by_default_makes_a_group_no_name_has() {
    let mut modes = InputModes::default();
    assert_eq!(modes.named("New"), None);
    let b = modes.create("B");
    modes.allow_text(b, "Y");
    modes.push(b);
    let mut modes = apply(modes, vec![block_by_default("New")]);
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
    let mut modes = apply(modes, vec![block_by_default("A")]);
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

#[test]
fn activate_context_turns_a_made_group_on() {
    let modes = run(
        InputModes::default(),
        &[
            ("CreateContext", "MenuContext"),
            ("EnableGameMessage", "MenuContext OpenMenuMessage"),
            ("ActivateContext", "MenuContext"),
        ],
    );
    assert!(modes.allows_text("OpenMenuMessage"));
}

#[test]
fn activate_context_on_an_unknown_name_changes_nothing() {
    let modes = run(InputModes::default(), &[("ActivateContext", "MenuContext")]);
    assert_eq!(modes.named("MenuContext"), None);
    assert!(!modes.allows_text("OpenMenuMessage"));
}

#[test]
fn activate_context_leaves_out_a_group_in_a_slot() {
    // PushContext puts the group in the interface's slot; the activate then does nothing, so once the pop empties
    // the slot the group is off.
    let modes = run(
        InputModes::default(),
        &[
            ("CreateContext", "MenuContext"),
            ("EnableGameMessage", "MenuContext OpenMenuMessage"),
            ("PushContext", "MenuContext"),
            ("ActivateContext", "MenuContext"),
            ("PopContext", "MenuContext"),
        ],
    );
    assert!(!modes.allows_text("OpenMenuMessage"));
}

#[test]
fn activate_context_twice_is_undone_by_one_deactivate() {
    let modes = run(
        InputModes::default(),
        &[
            ("CreateContext", "MenuContext"),
            ("EnableGameMessage", "MenuContext OpenMenuMessage"),
            ("ActivateContext", "MenuContext"),
            ("ActivateContext", "MenuContext"),
            ("DeactivateContext", "MenuContext"),
        ],
    );
    assert!(!modes.allows_text("OpenMenuMessage"));
}

/// A made group with its text, activated into the set.
const MENU_ON: [(&str, &str); 3] = [
    ("CreateContext", "MenuContext"),
    ("EnableGameMessage", "MenuContext OpenMenuMessage"),
    ("ActivateContext", "MenuContext"),
];

#[test]
fn deactivate_context_takes_a_group_out_of_the_set() {
    let mut commands = MENU_ON.to_vec();
    commands.push(("DeactivateContext", "MenuContext"));
    let modes = run(InputModes::default(), &commands);
    assert!(!modes.allows_text("OpenMenuMessage"));
}

#[test]
fn deactivate_context_on_an_unknown_name_changes_nothing() {
    let mut commands = MENU_ON.to_vec();
    commands.push(("DeactivateContext", "PopupContext"));
    let modes = run(InputModes::default(), &commands);
    assert_eq!(modes.named("PopupContext"), None);
    assert!(modes.allows_text("OpenMenuMessage"));
}

#[test]
fn deactivate_context_on_a_group_not_in_the_set_changes_nothing() {
    let mut commands = MENU_ON.to_vec();
    commands.push(("CreateContext", "PopupContext"));
    commands.push(("EnableGameMessage", "PopupContext ClosePopupMessage"));
    commands.push(("DeactivateContext", "PopupContext"));
    let modes = run(InputModes::default(), &commands);
    assert!(modes.allows_text("OpenMenuMessage"));
    assert!(!modes.allows_text("ClosePopupMessage"));
}

#[test]
fn deactivate_context_leaves_a_group_in_a_slot_on() {
    let modes = run(
        InputModes::default(),
        &[
            ("CreateContext", "MenuContext"),
            ("EnableGameMessage", "MenuContext OpenMenuMessage"),
            ("PushContext", "MenuContext"),
            ("DeactivateContext", "MenuContext"),
        ],
    );
    assert!(modes.allows_text("OpenMenuMessage"));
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

#[test]
fn enable_game_message_splits_at_the_first_space_untrimmed() {
    let enable = |args| ContextCommand::parse("EnableGameMessage", args);
    assert_eq!(
        enable("MenuContext SelectResponseMessage 3"),
        Some(ContextCommand::Enable(
            "MenuContext".into(),
            "SelectResponseMessage 3".into()
        ))
    );
    assert_eq!(
        enable("MenuContext  OpenMenuMessage "),
        Some(ContextCommand::Enable("MenuContext".into(), " OpenMenuMessage ".into()))
    );
    assert_eq!(
        enable(" MenuContext OpenMenuMessage"),
        Some(ContextCommand::Enable(
            String::new(),
            "MenuContext OpenMenuMessage".into()
        ))
    );
}

#[test]
fn enable_game_message_without_a_space_names_group_and_text_alike() {
    assert_eq!(
        ContextCommand::parse("EnableGameMessage", "OpenMenuMessage"),
        Some(ContextCommand::Enable(
            "OpenMenuMessage".into(),
            "OpenMenuMessage".into()
        ))
    );
    let modes = run(
        InputModes::default(),
        &[
            ("EnableGameMessage", "OpenMenuMessage"),
            ("ActivateContext", "OpenMenuMessage"),
        ],
    );
    assert!(modes.allows_text("OpenMenuMessage"));
}

#[test]
fn enable_game_message_makes_a_group_for_an_unknown_name() {
    let modes = run(
        InputModes::default(),
        &[("EnableGameMessage", "MenuContext OpenMenuMessage")],
    );
    assert!(modes.named("MenuContext").is_some());
    assert!(!modes.allows_text("OpenMenuMessage"));
    let modes = run(modes, &[("ActivateContext", "MenuContext")]);
    assert!(modes.allows_text("OpenMenuMessage"));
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

#[test]
fn block_game_message_stops_the_text_another_group_allows() {
    let mut commands = MENU_ON.to_vec();
    commands.push(("CreateContext", "PopupContext"));
    commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
    let modes = run(InputModes::default(), &commands);
    assert!(modes.allows_text("OpenMenuMessage"));
    let mut modes = run(modes, &[("ActivateContext", "PopupContext")]);
    assert!(!modes.allows_text("OpenMenuMessage"));
    modes = run(modes, &[("DeactivateContext", "PopupContext")]);
    assert!(modes.allows_text("OpenMenuMessage"));
}

#[test]
fn block_game_message_splits_at_the_first_space_untrimmed() {
    let block = |args| ContextCommand::parse("BlockGameMessage", args);
    assert_eq!(
        block("PopupContext SelectResponseMessage 3"),
        Some(ContextCommand::Block(
            "PopupContext".into(),
            "SelectResponseMessage 3".into()
        ))
    );
    assert_eq!(
        block("PopupContext  OpenMenuMessage "),
        Some(ContextCommand::Block("PopupContext".into(), " OpenMenuMessage ".into()))
    );
    assert_eq!(
        block(" PopupContext OpenMenuMessage"),
        Some(ContextCommand::Block(
            String::new(),
            "PopupContext OpenMenuMessage".into()
        ))
    );
}

#[test]
fn block_game_message_without_a_space_names_group_and_text_alike() {
    assert_eq!(
        ContextCommand::parse("BlockGameMessage", "OpenMenuMessage"),
        Some(ContextCommand::Block(
            "OpenMenuMessage".into(),
            "OpenMenuMessage".into()
        ))
    );
    let mut commands = MENU_ON.to_vec();
    commands.push(("BlockGameMessage", "OpenMenuMessage"));
    commands.push(("ActivateContext", "OpenMenuMessage"));
    let modes = run(InputModes::default(), &commands);
    assert!(!modes.allows_text("OpenMenuMessage"));
}

#[test]
fn block_game_message_makes_a_group_for_an_unknown_name() {
    let mut commands = MENU_ON.to_vec();
    commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
    let modes = run(InputModes::default(), &commands);
    assert!(modes.named("PopupContext").is_some());
    assert!(modes.allows_text("OpenMenuMessage"));
    let modes = run(modes, &[("ActivateContext", "PopupContext")]);
    assert!(!modes.allows_text("OpenMenuMessage"));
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

/// `FilterKeyboardInput` with this many arguments and this filter, its command applied to the gate.
fn filter(modes: InputModes, count: usize, text: &str) -> (Option<String>, InputModes) {
    match filter_keyboard_input(count, text) {
        Some((stored, command)) => (Some(stored), apply(modes, vec![command])),
        None => (None, modes),
    }
}

/// 0x0051C78F: one argument, and its string is the filter stored (0x00511188), as given.
#[test]
fn filter_keyboard_input_with_one_argument_stores_its_string_as_the_filter() {
    let (stored, _) = filter(InputModes::default(), 1, "<>:\"/\\|?* ");
    assert_eq!(stored.as_deref(), Some("<>:\"/\\|?* "));
}

/// JNZ 0x0051C798: no argument or more than one, nothing stored and no group pushed or popped.
#[test]
fn filter_keyboard_input_with_other_than_one_argument_changes_nothing() {
    for count in [0, 2, 3] {
        assert_eq!(filter_keyboard_input(count, "abc"), None);
        assert_eq!(filter_keyboard_input(count, ""), None);
    }
    // The group a filter pushed stays on through a call with two arguments and an empty filter.
    let (_, modes) = filter(InputModes::default(), 1, "abc");
    let (stored, modes) = filter(modes, 2, "");
    assert_eq!(stored, None);
    assert!(modes.allows_text(TEXT_INPUT_TEXT));
}

/// 0x0051111B, 0x0051116B: a filter with characters pushes `GUITextInput` into the set.
#[test]
fn filter_keyboard_input_with_a_filter_pushes_gui_text_input() {
    let modes = InputModes::default();
    assert!(!modes.allows_text(TEXT_INPUT_TEXT));
    let (_, modes) = filter(modes, 1, "abc");
    assert!(modes.allows_text(TEXT_INPUT_TEXT));
    assert_eq!(
        set_keyboard_filter("abc"),
        ContextCommand::Activate(Group::GUITextInput.name().to_owned())
    );
}

/// 0x0051111B, 0x00511143: an empty filter pops `GUITextInput` and is stored, so nothing is refused.
#[test]
fn filter_keyboard_input_with_an_empty_filter_pops_gui_text_input_and_clears_the_filter() {
    let (_, modes) = filter(InputModes::default(), 1, "abc");
    let (stored, modes) = filter(modes, 1, "");
    assert_eq!(stored.as_deref(), Some(""));
    assert!(!modes.allows_text(TEXT_INPUT_TEXT));
    assert_eq!(
        set_keyboard_filter(""),
        ContextCommand::Deactivate(Group::GUITextInput.name().to_owned())
    );
}

/// `Push` 0x00890D40 adds to a set and `Pop` 0x0088F8B0 removes from it: two filters in a row, then one empty,
/// leave the group off; an empty filter with the group off pops nothing else.
#[test]
fn filter_keyboard_input_pushes_once_however_many_filters_and_one_empty_pops_it() {
    let (_, modes) = filter(InputModes::default(), 1, "abc");
    let (_, modes) = filter(modes, 1, "xyz");
    let (_, modes) = filter(modes, 1, "");
    assert!(!modes.allows_text(TEXT_INPUT_TEXT));
    let modes = run(modes, &MENU_ON);
    let (_, after) = filter(modes, 1, "");
    assert!(after.allows_text("OpenMenuMessage"));
    assert!(!after.allows_text(TEXT_INPUT_TEXT));
}
