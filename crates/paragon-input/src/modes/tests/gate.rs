use super::super::*;

/// `SetAllowAllText` (0x0088E690) sets byte +0x2C, its one call (0x006DE6DA) on MapInputs with 1: that group on,
/// any text goes through, one it names nowhere included (`AllowsText` 0x0088F1D0).
#[test]
fn set_allow_all_text_lets_every_text_through_the_map_inputs_group() {
    let mut modes = InputModes::default();
    assert!(!modes.allows_text("SomeMessage"));
    modes.activate(Slot::Interface, Group::MapInputs);
    assert!(modes.allows_text("SomeMessage"));
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    assert!(modes.allows_text(""));
}

/// Without byte +0x2C, `AllowsText` (0x0088F1D0) finds the text in the group's allowed-text map at +0x30: a node
/// other than the end returns 1 (0x0088F214).
#[test]
fn allows_text_lets_a_text_the_group_allows_through() {
    let mut modes = InputModes::default();
    let group = modes.create("SomeContext");
    modes.allow_text(group, "SomeMessage");
    modes.push(group);
    assert!(modes.allows_text("SomeMessage"));
}

/// The end node (the head at +0x34) returns 0 (0x0088F20C): the std::map<wstring> lookup is exact, so a text the
/// group does not name, one differing only in case, and a prefix or extension of an allowed one are not allowed.
#[test]
fn allows_text_matches_the_allowed_text_exactly() {
    let mut modes = InputModes::default();
    let group = modes.create("SomeContext");
    modes.allow_text(group, "SomeMessage");
    modes.push(group);
    assert!(!modes.allows_text("OtherMessage"));
    assert!(!modes.allows_text("somemessage"));
    assert!(!modes.allows_text("Some"));
    assert!(!modes.allows_text("SomeMessage 1"));
    assert!(!modes.allows_text(""));
}

/// `Allow` (0x0088F810) writes only the group's allowed map (+0x30): allowing a text the group already bars by name
/// (+0x5C) leaves it barred, and another group, on alone, does not take the text.
#[test]
fn allow_text_after_a_bar_leaves_the_bar_and_other_groups() {
    let mut modes = InputModes::default();
    let group = modes.create("SomeContext");
    let other = modes.create("OtherContext");
    modes.bar_text(group, "SomeMessage");
    modes.allow_text(group, "SomeMessage");
    modes.push(group);
    assert!(!modes.allows_text("SomeMessage"));
    modes.pop(group);
    modes.push(other);
    assert!(!modes.allows_text("SomeMessage"));
}

/// `Bar` (0x0088F860) skips the insert for a text already barred (0x0088F892): barring it twice answers as once.
#[test]
fn bar_text_twice_leaves_the_same_answers() {
    let build = |times: usize| {
        let mut modes = InputModes::default();
        let open = modes.create("OpenContext");
        modes.allow_text(open, "X");
        modes.allow_text(open, "Y");
        modes.push(open);
        let bar = modes.create("BarContext");
        for _ in 0..times {
            modes.bar_text(bar, "X");
        }
        modes.push(bar);
        modes
    };
    let (once, twice) = (build(1), build(2));
    for text in ["X", "Y", "Z"] {
        assert_eq!(once.allows_text(text), twice.allows_text(text), "{text}");
    }
    assert!(!twice.allows_text("X"));
    assert!(twice.allows_text("Y"));
}

/// `Bar` (0x0088F860) writes only the group's barred map (+0x5C): its allowed texts still pass, and with it off
/// another group lets the barred text through.
#[test]
fn bar_text_leaves_the_groups_allowed_texts_and_other_groups() {
    let mut modes = InputModes::default();
    let group = modes.create("SomeContext");
    modes.allow_text(group, "AllowedMessage");
    modes.bar_text(group, "SomeMessage");
    let other = modes.create("OtherContext");
    modes.allow_text(other, "SomeMessage");
    modes.push(group);
    assert!(modes.allows_text("AllowedMessage"));
    modes.pop(group);
    modes.push(other);
    assert!(modes.allows_text("SomeMessage"));
}

/// The walk (0x0088F430) asks the three slots (+0xB0, +0xB4, +0xB8; 0x0088F450-0x0088F48E) and then the set (+0xBC;
/// 0x0088F4C0-0x0088F58B): a group allowing the text lets it through from any of the four places, alone.
#[test]
fn allows_text_reads_every_slot_and_the_set() {
    for place in 0..4 {
        let mut modes = InputModes::default();
        let group = modes.create("AllowContext");
        modes.allow_text(group, "SomeMessage");
        match place {
            0 => modes.activate(Slot::GameMode, group),
            1 => modes.activate(Slot::Interface, group),
            2 => modes.activate(Slot::Cursor, group),
            _ => modes.push(group),
        }
        assert!(modes.allows_text("SomeMessage"), "place {place}");
    }
}

/// A bar from any group on refuses the text (0x0088F483 in the slots, 0x0088F545 in the set), whether the group
/// allowing it sits before the barring one in the walk or after it.
#[test]
fn allows_text_is_refused_by_a_bar_before_or_after_the_allowing_group() {
    let places = [Slot::GameMode, Slot::Interface, Slot::Cursor];
    let mut cases: Vec<(Option<Slot>, Option<Slot>)> = Vec::new();
    for a in places {
        for b in places {
            if a != b {
                cases.push((Some(a), Some(b)));
            }
        }
        cases.push((Some(a), None));
        cases.push((None, Some(a)));
    }
    for (allow_at, bar_at) in cases {
        let mut modes = InputModes::default();
        let allow = modes.create("AllowContext");
        modes.allow_text(allow, "SomeMessage");
        let bar = modes.create("BarContext");
        modes.bar_text(bar, "SomeMessage");
        for (group, at) in [(allow, allow_at), (bar, bar_at)] {
            match at {
                Some(slot) => modes.activate(slot, group),
                None => modes.push(group),
            }
        }
        assert!(!modes.allows_text("SomeMessage"), "allow {allow_at:?}, bar {bar_at:?}");
    }
}

/// A group on that neither allows nor bars the text changes no answer: the allowed text still passes, the one no
/// group allows still does not.
#[test]
fn allows_text_is_unchanged_by_a_group_that_does_not_name_the_text() {
    let mut modes = InputModes::default();
    let allow = modes.create("AllowContext");
    modes.allow_text(allow, "SomeMessage");
    modes.activate(Slot::Interface, allow);
    let other = modes.create("OtherContext");
    modes.allow_text(other, "OtherMessage");
    modes.bar_text(other, "BarredMessage");
    assert!(modes.allows_text("SomeMessage"));
    assert!(!modes.allows_text("NamedNowhere"));
    modes.push(other);
    assert!(modes.allows_text("SomeMessage"));
    assert!(!modes.allows_text("NamedNowhere"));
    modes.pop(other);
    modes.activate(Slot::Cursor, other);
    assert!(modes.allows_text("SomeMessage"));
    assert!(!modes.allows_text("NamedNowhere"));
}

/// Allowing every text overrides no other group's bar: the walk (0x0088F430) answers no for a text a group on bars,
/// yes for the rest.
#[test]
fn set_allow_all_text_does_not_override_another_groups_bar() {
    let mut modes = InputModes::default();
    let bar = modes.create("BarContext");
    modes.bar_text(bar, "SaveGameMessage -1 2");
    modes.activate(Slot::Interface, Group::MapInputs);
    modes.push(bar);
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
    assert!(modes.allows_text("SomeMessage"));
    // A group barring every text it does not allow bars them all beside MapInputs too.
    modes.block_game_messages_by_default(bar);
    assert!(!modes.allows_text("SomeMessage"));
}

/// The groups' input rules, a row each (the groups on, by slot or pushed, then each input's answer):
/// 1. `InputModeGroup::AllowsInput` (0x0088EC00) answers whether the input is in the group's allowed map (+4,
///    filled by `Allow` 0x0088F750): the console's one allowed input goes through with it on alone, another does
///    not.
/// 2. Only the allowed map is read: a group that bars inputs, by name (+0x18) or every one it does not allow (+1),
///    allows none, so on alone it lets nothing through.
/// 3. Byte +0x2C is for texts: `AllowsInput` (0x0088EC00) answers from the allowed-input map at +4 alone
///    (0x0088EC18), so MapInputs, allowing every text and no input, alone lets no input through.
/// 4. `BarsInput` (0x0088EC40) asks `AllowsInput` (0x0088EC52) when byte +1 is set: the console's allowed input is
///    not barred and goes through beside the explore mode, while every other is barred, even one the explore mode
///    allows.
/// 5. The walk (`InputModes::AllowsInput` 0x0088EDE0) takes a group's allow as its yes only when no group on bars
///    the input: the explore mode's walk is barred by `Effect_DisableMovement`, its camera keys are not.
/// 6. `BarsInput` (0x0088EC40) bars an input in the group's barred map (+0x18, 0x0088EC6A): `Effect_DisableInput`
///    stops the explore mode's walk though the explore mode allows it. Byte +1 clear (0x0088EC4F skips to the map),
///    a group bars only what it names: beside it the explore mode's camera keys and cursor still go through.
/// 7. Byte +1 set, an input the group does not allow is barred (0x0088EC59 to 0x0088EC91): DisableAll, allowing
///    none, stops every input the explore mode allows.
/// 8. The walk reads all three slots (+0xB0..+0xB8): a group allowing the input in any one of them lets it through.
/// 9. One bar answers no at once (0x0088EE93), however many groups on allow the input: the explore mode and a
///    focused text field both allow the cursor, DisableAll beside them bars it.
/// 10. Where the allowing and barring groups sit does not change the answer: a bar in a slot refuses what a set
///     group allows, and a bar in a slot before or after the allowing slot refuses it too.
/// 11. Groups on that neither allow nor bar the input change nothing: the explore mode's camera key goes through
///     beside a text field and MapInputs, which name no such input.
#[test]
fn allows_input_0x0088ede0_takes_an_allow_no_group_on_bars() {
    use Group as G;
    use NumberedInput as N;
    use Slot::{Cursor, GameMode, Interface};
    let (walk, camera, cursor) = (N::MoveCharacterForward, N::MoveCameraLeft, N::CursorPosition);
    let rows: [(&[(Option<Slot>, Group)], &[(NumberedInput, bool)]); 18] = [
        (&[(None, G::Console)], &[(cursor, true), (walk, false)]),
        (&[(None, G::EffectDisableMovement)], &[(walk, false), (cursor, false)]),
        (&[(None, G::DisableAll)], &[(cursor, false), (walk, false)]),
        (&[(Some(Interface), G::MapInputs)], &[(walk, false), (cursor, false)]),
        (&[(Some(GameMode), G::GameModeExplore)], &[(camera, true), (walk, true)]),
        (
            &[(Some(GameMode), G::GameModeExplore), (None, G::Console)],
            &[(cursor, true), (camera, false), (walk, false)],
        ),
        (
            &[(Some(GameMode), G::GameModeExplore), (None, G::EffectDisableMovement)],
            &[(walk, false), (camera, true)],
        ),
        (
            &[(Some(GameMode), G::GameModeExplore), (None, G::EffectDisableInput)],
            &[
                (walk, false),
                (N::MoveCharacterLeft, false),
                (camera, true),
                (cursor, true),
            ],
        ),
        (
            &[(Some(GameMode), G::GameModeExplore), (None, G::DisableAll)],
            &[(walk, false), (camera, false), (cursor, false)],
        ),
        (&[(Some(GameMode), G::Console)], &[(cursor, true), (walk, false)]),
        (&[(Some(Interface), G::Console)], &[(cursor, true), (walk, false)]),
        (&[(Some(Cursor), G::Console)], &[(cursor, true), (walk, false)]),
        (
            &[(Some(GameMode), G::GameModeExplore), (None, G::GUITextInput)],
            &[(cursor, true)],
        ),
        (
            &[
                (Some(GameMode), G::GameModeExplore),
                (None, G::GUITextInput),
                (Some(Interface), G::DisableAll),
            ],
            &[(cursor, false)],
        ),
        (&[(None, G::Console), (Some(Cursor), G::DisableAll)], &[(cursor, false)]),
        (
            &[(Some(GameMode), G::GameModeExplore), (Some(Interface), G::DisableAll)],
            &[(camera, false)],
        ),
        (
            &[(Some(GameMode), G::DisableAll), (Some(Cursor), G::GameModeExplore)],
            &[(camera, false)],
        ),
        (
            &[
                (Some(GameMode), G::GameModeExplore),
                (Some(Interface), G::MapInputs),
                (None, G::GUITextInput),
            ],
            &[(camera, true)],
        ),
    ];
    for (on, answers) in rows {
        let mut modes = InputModes::default();
        for &(slot, group) in on {
            match slot {
                Some(slot) => modes.activate(slot, group),
                None => modes.push(group),
            }
        }
        for &(input, want) in answers {
            assert_eq!(modes.allows_input(input), want, "{on:?}: {input:?}");
        }
    }
}

/// `BlockGameMessagesByDefault` (0x0051C390) sets the group's byte +0 (0x0051C3E9): with the group on, a text it
/// neither allows nor bars is barred, even one another group on allows (`BarsText` 0x0088F220; the walk
/// 0x0088F430).
#[test]
fn block_game_messages_by_default_bars_a_text_the_group_does_not_allow() {
    let mut modes = InputModes::default();
    let open = modes.create("OpenContext");
    modes.allow_text(open, "SaveGameMessage -1 2");
    modes.push(open);
    let popup = modes.create("PopupContext");
    modes.push(popup);
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    modes.block_game_messages_by_default(popup);
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
}

/// A text the blocked group allows still passes (`BarsText` 0x0088F220 asks `AllowsText` 0x0088F1D0), but one it
/// both allows and bars by name stays barred.
#[test]
fn block_game_messages_by_default_lets_an_allowed_text_through() {
    let mut modes = InputModes::default();
    let popup = modes.create("PopupContext");
    modes.allow_text(popup, "SelectResponseMessage 3");
    modes.allow_text(popup, "SkipCutsceneMessage");
    modes.bar_text(popup, "SkipCutsceneMessage");
    modes.block_game_messages_by_default(popup);
    modes.push(popup);
    assert!(modes.allows_text("SelectResponseMessage 3"));
    assert!(!modes.allows_text("SkipCutsceneMessage"));
}

/// `BarsText` (0x0088F220) bars a text found in the group's barred map (+0x5C, 0x0088F249), with byte +0 clear: the
/// walk (0x0088F430) refuses it though another group on allows it, and passes that group's other texts.
#[test]
fn bars_text_bars_a_text_the_group_names() {
    let mut modes = InputModes::default();
    let open = modes.create("OpenContext");
    modes.allow_text(open, "SkipCutsceneMessage");
    modes.allow_text(open, "SaveGameMessage -1 2");
    modes.push(open);
    let bar = modes.create("BarContext");
    modes.bar_text(bar, "SkipCutsceneMessage");
    modes.push(bar);
    assert!(!modes.allows_text("SkipCutsceneMessage"));
    assert!(modes.allows_text("SaveGameMessage -1 2"));
}

/// With byte +0 clear (0x0088F22E skips `AllowsText`), a group bars only what it names, exactly
/// (std::map<wstring>): a text it neither allows nor bars, a case variant, a prefix and an extension of its barred
/// text all pass the walk when another group allows them.
#[test]
fn bars_text_without_the_flag_bars_only_the_exact_text_it_names() {
    let mut modes = InputModes::default();
    let open = modes.create("OpenContext");
    for text in [
        "OtherMessage",
        "skipcutscenemessage",
        "SkipCutscene",
        "SkipCutsceneMessage 1",
    ] {
        modes.allow_text(open, text);
    }
    modes.push(open);
    let bar = modes.create("BarContext");
    modes.bar_text(bar, "SkipCutsceneMessage");
    modes.push(bar);
    assert!(modes.allows_text("OtherMessage"));
    assert!(modes.allows_text("skipcutscenemessage"));
    assert!(modes.allows_text("SkipCutscene"));
    assert!(modes.allows_text("SkipCutsceneMessage 1"));
}

/// Byte +0 asks `AllowsText` (0x0088F231), which with byte +0x2C set allows every text: MapInputs blocking by
/// default bars nothing, and still bars what it names (0x0088F249).
#[test]
fn bars_text_with_the_flag_on_a_group_allowing_every_text_bars_only_what_it_names() {
    let mut modes = InputModes::default();
    let map_inputs = GroupId::from(Group::MapInputs);
    modes.block_game_messages_by_default(map_inputs);
    modes.activate(Slot::Interface, Group::MapInputs);
    assert!(modes.allows_text("SomeMessage"));
    assert!(modes.allows_text(""));
    modes.bar_text(map_inputs, "SomeMessage");
    assert!(!modes.allows_text("SomeMessage"));
    assert!(modes.allows_text("OtherMessage"));
}

/// Only the named group's byte is set: another group, on alone, lets its texts through as before.
#[test]
fn block_game_messages_by_default_changes_only_the_named_group() {
    let mut modes = InputModes::default();
    let popup = modes.create("PopupContext");
    let other = modes.create("OtherContext");
    modes.allow_text(other, "SaveGameMessage -1 2");
    modes.block_game_messages_by_default(popup);
    modes.push(other);
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    assert!(!modes.allows_text("SkipCutsceneMessage"));
}

/// The group is the one of the name (0x00890C60), and setting it puts nothing on: while it is off the answers stay,
/// and once it is on its rule holds.
#[test]
fn block_game_messages_by_default_on_a_group_off_changes_no_answer() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    let popup = modes.create("PopupContext");
    let named = modes.named("PopupContext").unwrap();
    assert_eq!(named, popup);
    modes.block_game_messages_by_default(named);
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    modes.push(popup);
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
}
