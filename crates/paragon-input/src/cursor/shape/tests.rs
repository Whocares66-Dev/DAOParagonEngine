use super::*;
use crate::cursor::set_cursor;

/// What outranks the interface's cursor in the explore mode: the middle button's pan, then an ability being aimed;
/// and a cursor object (a party member under a portrait) sends the choice to the object's own cursor, not the
/// movie's.
#[test]
fn the_pan_the_aim_and_a_portrait_outrank_the_interface_cursor() {
    assert_eq!(early(Some(true), true, false, true), Early::Name("panning"));
    assert_eq!(early(Some(false), false, false, false), Early::Name("panning1"));
    assert_eq!(early(None, true, false, true), Early::Name("standard_targeting"));
    assert_eq!(early(None, true, true, false), Early::Pick);
    assert_eq!(early(None, false, false, false), Early::Pick);
}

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

/// 0x0070FE30-0x0070FE39: a cursor object `GetObjectById` does not find sets no cursor and leaves the hover.
#[test]
fn update_cursor_shape_0x0070f600_a_missing_object_sets_nothing() {
    assert_eq!(explore_pick(false, Some((4, false)), true, true), Picked::Nothing);
    assert_eq!(
        cursor_hover_step(false, false, Some(false), false, false),
        HoverStep::Untouched
    );
}

/// 0x0070FE3F-0x0070FFAE: an object found steps the hover and takes the object's own cursor
/// (`GetObjectCursorName`).
#[test]
fn update_cursor_shape_0x0070f600_an_object_takes_its_own_cursor_and_hovers() {
    assert_eq!(explore_pick(false, Some((9, true)), false, true), Picked::Object(9));
    assert_eq!(
        cursor_hover_step(false, false, Some(true), false, false),
        HoverStep::Hover
    );
}

/// 0x0070FFB3-0x00710008: walkable ground clears the look target and is "standard", or "standard_pressed" while the
/// pre-move byte is armed.
#[test]
fn update_cursor_shape_0x0070f600_walkable_ground_is_standard() {
    assert_eq!(explore_pick(false, None, true, false), Picked::Name(STANDARD));
    assert_eq!(explore_pick(false, None, true, true), Picked::Name(STANDARD_PRESSED));
    assert_eq!(cursor_hover_step(false, false, None, false, false), HoverStep::Clear);
}

/// 0x0071000D-0x007100D6: any other ground, or nothing picked, clears the look target and is "invalid_move", the
/// pre-move byte making no difference.
#[test]
fn update_cursor_shape_0x0070f600_other_ground_is_invalid_move() {
    assert_eq!(explore_pick(false, None, false, false), Picked::Name(INVALID_MOVE));
    assert_eq!(explore_pick(false, None, false, true), Picked::Name(INVALID_MOVE));
    assert_eq!(cursor_hover_step(false, false, None, false, false), HoverStep::Clear);
}

/// `GameMode::UpdateCursorShape` (0x00694800) is the cursor of every mode that does not override it: the dead, GUI,
/// fly-camera, fixed, start-menu, loading, character creation and party picker modes ask for the empty name, so
/// `GUISystem::SetCursor` (0x00523960) shows the interface's own cursor.
#[test]
fn update_cursor_shape_0x00694800_asks_the_base_modes_for_the_interface_cursor() {
    use paragon_types::GameMode;
    for mode in [
        GameMode::Dead,
        GameMode::Gui,
        GameMode::FlyCam,
        GameMode::Fixed,
        GameMode::Pregame,
        GameMode::Loading,
        GameMode::CharGen,
        GameMode::PartyPicker,
    ] {
        assert_eq!(update_cursor_shape(mode), ModeCursor::Interface, "{mode:?}");
    }
    assert_eq!(set_cursor("", STANDARD), STANDARD);
    assert_eq!(set_cursor("", "ibeam"), "ibeam");
}

/// The modes that override slot 0x70 do not take the base's empty name: explore and combat pick by what is under
/// the pointer (0x0070F600), a conversation, a cutscene and a movie have the idle cursor (0x0068CD50).
#[test]
fn update_cursor_shape_0x00694800_is_overridden_by_explore_combat_and_the_idle_modes() {
    use paragon_types::GameMode;
    assert_eq!(update_cursor_shape(GameMode::Explore), ModeCursor::Pick);
    assert_eq!(update_cursor_shape(GameMode::Combat), ModeCursor::Pick);
    for mode in [GameMode::Dialog, GameMode::Cutscene, GameMode::Movie] {
        assert_eq!(update_cursor_shape(mode), ModeCursor::Idle, "{mode:?}");
    }
}

/// `GameMode::UpdateCursorShape` (0x00694800) reads nothing but the mode: its answer takes no pointer, button or dt
/// (the float argument is popped unread, 0x00694873), so a base mode asks for the empty name on every frame alike,
/// and the name reaching the platform is only ever the interface's own cursor of that frame.
#[test]
fn update_cursor_shape_0x00694800_asks_the_same_every_frame() {
    use paragon_types::GameMode;
    let first = update_cursor_shape(GameMode::Gui);
    for _ in 0..3 {
        assert_eq!(update_cursor_shape(GameMode::Gui), first);
    }
    for interface in [STANDARD, "hand", "hand2"] {
        assert_eq!(set_cursor("", interface), interface);
    }
}
