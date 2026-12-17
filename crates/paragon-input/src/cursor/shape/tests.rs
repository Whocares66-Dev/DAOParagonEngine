use super::*;

/// 0x0070F640-0x0070F707: the pan's name ("panning" while the grab is under way, else "panning1") comes before
/// everything else, and the function then returns without reaching the hover.
#[test]
fn update_cursor_shape_0x0070f600_pans_first_and_leaves_the_hover() {
    for (over, object, aiming) in [(false, false, false), (true, false, true), (false, true, false)] {
        assert_eq!(early(Some(true), over, object, aiming), Early::Name("panning"));
        assert_eq!(early(Some(false), over, object, aiming), Early::Name("panning1"));
    }
    for object in [None, Some(true), Some(false)] {
        assert_eq!(cursor_hover_step(true, true, object, true, true), HoverStep::Untouched);
        assert_eq!(
            cursor_hover_step(true, false, object, false, false),
            HoverStep::Untouched
        );
    }
}

/// 0x0070F709-0x0070F7AE: over the interface with no cursor object, the look target is cleared, and the cursor is
/// "standard_targeting" while aiming, else the empty name (the interface's own).
#[test]
fn update_cursor_shape_0x0070f600_over_the_interface_clears_the_look_and_asks_the_interface() {
    assert_eq!(early(None, true, false, false), Early::Interface);
    assert_eq!(early(None, true, false, true), Early::Name("standard_targeting"));
    for (selecting, aiming) in [(false, false), (true, true), (true, false), (false, true)] {
        assert_eq!(
            cursor_hover_step(false, true, None, selecting, aiming),
            HoverStep::Clear
        );
    }
}

/// 0x0070F72F: a cursor object over the interface (a portrait's party member) sends the choice on, to the object's
/// own cursor and its hover.
#[test]
fn update_cursor_shape_0x0070f600_a_portrait_object_is_not_the_interfaces() {
    assert_eq!(early(None, true, true, false), Early::Pick);
    assert_eq!(early(None, true, true, true), Early::Pick);
    assert_eq!(
        cursor_hover_step(false, true, Some(true), false, false),
        HoverStep::Hover
    );
    assert_eq!(explore_pick(false, Some((4, true)), false, false), Picked::Object(4));
}

/// 0x0070F7B0-0x0070F7EF: the select button held is "standard_pressed" whatever is under the cursor, and the hover
/// is not reached.
#[test]
fn update_cursor_shape_0x0070f600_select_held_is_standard_pressed() {
    for object in [None, Some((4, true)), Some((4, false))] {
        for walkable in [false, true] {
            assert_eq!(
                explore_pick(true, object, walkable, false),
                Picked::Name(STANDARD_PRESSED)
            );
        }
    }
    for object in [None, Some(true)] {
        assert_eq!(
            cursor_hover_step(false, false, object, true, false),
            HoverStep::Untouched
        );
    }
}

/// 0x0070F7F4-0x0070FE1C: while an ability is aimed the hover is neither stepped nor cleared, over an object or the
/// ground.
#[test]
fn update_cursor_shape_0x0070f600_aiming_leaves_the_hover() {
    for object in [None, Some(true), Some(false)] {
        assert_eq!(
            cursor_hover_step(false, false, object, false, true),
            HoverStep::Untouched
        );
    }
}

/// 0x0070F651, 0x0070F7CA and the 0x4A reads: the buttons are numbered inputs asked through the groups' gate
/// (`Input::IsDown` 0x00892340). The pan's is let through by the explore mode itself; the select's by the cursor's
/// groups but by none of the aim's, so an aim never shows "standard_pressed"; the aim's "_pressed" over a valid
/// target alone.
#[test]
fn update_cursor_shape_0x0070f600_reads_its_buttons_through_the_groups() {
    use crate::modes::{InputModes, Slot};
    use crate::tables::{Group, NumberedInput};
    let allowed = |cursor: Group, input: NumberedInput| {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.activate(Slot::Cursor, cursor);
        modes.allows_input(input)
    };
    for cursor in [
        Group::CursorOverNull,
        Group::CursorOverStaticGeometry,
        Group::CursorOverHostileNPC,
    ] {
        assert!(allowed(cursor, NumberedInput::CameraPanMode), "{cursor:?}");
        assert!(allowed(cursor, NumberedInput::PreSelection), "{cursor:?}");
        assert!(!allowed(cursor, NumberedInput::PrePerformAbility), "{cursor:?}");
    }
    for cursor in [
        Group::TargetingModeOverValidTarget,
        Group::TargetingModeOverInvalidTarget,
        Group::TargetingModeOverGUI,
    ] {
        assert!(allowed(cursor, NumberedInput::CameraPanMode), "{cursor:?}");
        assert!(!allowed(cursor, NumberedInput::PreSelection), "{cursor:?}");
    }
    assert!(allowed(
        Group::TargetingModeOverValidTarget,
        NumberedInput::PrePerformAbility
    ));
    assert!(!allowed(
        Group::TargetingModeOverInvalidTarget,
        NumberedInput::PrePerformAbility
    ));
    assert!(!allowed(Group::TargetingModeOverGUI, NumberedInput::PrePerformAbility));
}

/// UpdateCursorShape (0x0070F600) looks up a cursor object before checking the ground.
/// A failed lookup leaves the cursor and hover alone (0x0070FE39). Ground clears the hover.
#[test]
fn object_and_ground_picks_choose_the_cursor_and_hover() {
    assert_eq!(early(None, false, false, false), Early::Pick);
    for (object, walkable, pressed, cursor, hover) in [
        (Some((4, false)), true, true, Picked::Nothing, HoverStep::Untouched),
        (Some((9, true)), false, true, Picked::Object(9), HoverStep::Hover),
        (None, true, false, Picked::Name("standard"), HoverStep::Clear),
        (None, true, true, Picked::Name("standard_pressed"), HoverStep::Clear),
        (None, false, false, Picked::Name("invalid_move"), HoverStep::Clear),
        (None, false, true, Picked::Name("invalid_move"), HoverStep::Clear),
    ] {
        assert_eq!(
            explore_pick(false, object, walkable, pressed),
            cursor,
            "{object:?} {walkable} {pressed}"
        );
        assert_eq!(
            cursor_hover_step(false, false, object.map(|(_, found)| found), false, false),
            hover
        );
    }
}

/// GameMode::UpdateCursorShape (0x00694800) delegates to the interface unless the mode
/// overrides it with the explore pick (0x0070F600) or the dialog idle cursor (0x0068CD50).
#[test]
fn cursor_strategy_by_game_mode() {
    use paragon_types::GameMode::*;
    for (modes, cursor) in [
        (
            &[Dead, Gui, FlyCam, Fixed, Pregame, Loading, CharGen, PartyPicker][..],
            ModeCursor::Interface,
        ),
        (&[Explore, Combat], ModeCursor::Pick),
        (&[Dialog, Cutscene, Movie], ModeCursor::Idle),
    ] {
        for &mode in modes {
            assert_eq!(update_cursor_shape(mode), cursor, "{mode:?}");
        }
    }
}
