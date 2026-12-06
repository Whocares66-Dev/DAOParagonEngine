//! A door: whether it cuts the sight between its rooms (`DoorBlocks` 0x0074BCC0), its fade (`UpdateDoorCollision`
//! 0x0074E850 from a state change and `ShowRoofsForScene` 0x006403F0), and the state table's animations it plays
//! (`PlaceableStateTable::GetTransitionAnimation` 0x00A3BA80).

use super::*;
use crate::world::doors::get_transition_animation;
use crate::world::objects::door::{OPEN_DOOR_ALPHA, door_blocks};

/// Whenever a door's sight is asked, the door shall block exactly while it is active and its current state's BlockVis is
/// set. [CCPlaceable::DoorBlocks 0x0074BCC0]
#[test]
fn a_door_blocks_while_active_and_shut() {
    #[rustfmt::skip]
    let cases = [("shut", CLOSED, true, true), ("locked", LOCKED, true, true), ("open", OPENED, true, false), ("shut and inactive", CLOSED, false, false)];
    for (case, s, active, blocks) in cases {
        let (mut w, p, _) = stage(DOOR, s);
        w.activity_mut(p).unwrap().active = active;
        assert_eq!(door_blocks(&w, Some(&DOORS), p), blocks, "{case}");
    }
}

/// When a door's state changes or a scene begins or ends, the door shall immediately be drawn at 0.6 while open outside
/// a conversation or cutscene, and at 1.0 otherwise. [UpdateDoorCollision 0x0074E850 from ForScript_SetPlaceableState
/// 0x0074F9D0; GameModeController::ShowRoofsForScene 0x006403F0]
#[test]
fn a_doors_fade_is_written_at_its_state_change_and_the_scenes_edges() {
    const EFFECT: f32 = 0.25;
    let fade = |w: &World, p: u32| w.model_state(p).unwrap().fade_scale;
    let (mut w, p, _) = stage(DOOR, CLOSED);
    set_state(&mut w, p, OPENED);
    assert_eq!(fade(&w, p), OPEN_DOOR_ALPHA);
    w.model_state_mut(p).unwrap().fade_scale = EFFECT;
    assert_eq!(fade(&w, p), EFFECT, "nothing writes it between the calls");
    set_state(&mut w, p, CLOSED);
    assert_eq!(fade(&w, p), 1.0);
    set_state(&mut w, p, OPENED);
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Dialog);
    doors(&mut w).show_doors_for_scene(false);
    assert_eq!(fade(&w, p), 1.0, "in the scene");
    doors(&mut w).show_doors_for_scene(true);
    assert_eq!(fade(&w, p), OPEN_DOOR_ALPHA, "the scene's end");
    let (mut w, chest, _) = stage(CHEST, CLOSED);
    w.model_state_mut(chest).unwrap().fade_scale = EFFECT;
    set_state(&mut w, chest, OPENED);
    assert_eq!(fade(&w, chest), EFFECT, "not a door");
}

/// When a transition's animation is asked, the state table shall immediately answer cell [from][to], a `to` of 0xFFFF
/// the idle [from][from], none for a state's 16 bits not below its rows or a cell of 0, a negative cell whole.
/// [PlaceableStateTable::GetTransitionAnimation 0x00A3BA80: 0x00A3BA8A, 0x00A3BA97, 0x00A3BA9A, 0x00A3BA9E, 0x00A3BAA1,
/// 0x00A3BAAE, 0x00A3BAB5; ForScript_SetPlaceableState 0x0074FA1F, 0x0074FA35, 0x0074FA7F]
#[test]
fn a_transitions_animation_is_its_cell_from_to() {
    // A table of three states whose cell [from][to] is 10 * from + to + 1, with [2][2] 0 and [1][0] -5.
    let cell = |from: i32, to: i32| match (from, to) {
        (2, 2) => Some(0),
        (1, 0) => Some(-5),
        (0..3, 0..3) => Some(10 * from + to + 1),
        _ => None,
    };
    struct Case {
        name: &'static str,
        rows: i32,
        from: i32,
        to: i32,
        animation: Option<i32>,
    }
    const fn row(name: &'static str, rows: i32, from: i32, to: i32, animation: Option<i32>) -> Case {
        Case {
            name,
            rows,
            from,
            to,
            animation,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("[0][1]", 3, 0, 1, Some(2)),
        row("[1][2]", 3, 1, 2, Some(13)),
        row("[2][0]", 3, 2, 0, Some(21)),
        row("[1][1]", 3, 1, 1, Some(12)),
        row("0xFFFF is the idle", 3, 1, 0xFFFF, Some(12)),
        row("-1 is the idle", 3, 0, -1, Some(1)),
        row("the idle of a cell 0", 3, 2, -1, None),
        row("a from past the rows", 3, 3, 0, None),
        row("a from at a smaller table's rows", 2, 2, 0, None),
        row("a to past the rows", 3, 0, 3, None),
        row("a to at a smaller table's rows", 2, 0, 2, None),
        row("the idle of a from in the table", 2, 1, -1, Some(12)),
        row("the idle of a from past it", 1, 1, -1, None),
        row("each state's 16 bits", 3, 0x1_0000, 0x1_0001, Some(2)),
        row("a from's 16 bits", 3, 0x1_0002, 0, Some(21)),
        row("a from of -1 is 0xFFFF", 3, -1, 0, None),
        row("a cell of 0 is none", 3, 2, 2, None),
        row("a negative cell whole", 3, 1, 0, Some(-5)),
    ];
    for case in cases {
        assert_eq!(
            get_transition_animation(case.rows, case.from, case.to, cell),
            case.animation,
            "{}",
            case.name
        );
    }
    assert_eq!(
        get_transition_animation(i32::MAX, -1, 0, |_, _| Some(7)),
        Some(7),
        "0xFFFF below the rows"
    );
}
