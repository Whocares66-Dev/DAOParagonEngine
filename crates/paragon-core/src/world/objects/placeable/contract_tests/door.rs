//! State controller animations for the doors the host plays (0x00A3BA80).

use crate::world::doors::get_transition_animation;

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
    #[rustfmt::skip]
    let cases = [
        ("[0][1]", 3, 0, 1, Some(2)),
        ("[1][2]", 3, 1, 2, Some(13)),
        ("[2][0]", 3, 2, 0, Some(21)),
        ("[1][1]", 3, 1, 1, Some(12)),
        ("0xFFFF is the idle", 3, 1, 0xFFFF, Some(12)),
        ("-1 is the idle", 3, 0, -1, Some(1)),
        ("the idle of a cell 0", 3, 2, -1, None),
        ("a from past the rows", 3, 3, 0, None),
        ("a from at a smaller table's rows", 2, 2, 0, None),
        ("a to past the rows", 3, 0, 3, None),
        ("a to at a smaller table's rows", 2, 0, 2, None),
        ("the idle of a from in the table", 2, 1, -1, Some(12)),
        ("the idle of a from past it", 1, 1, -1, None),
        ("each state's 16 bits", 3, 0x1_0000, 0x1_0001, Some(2)),
        ("a from's 16 bits", 3, 0x1_0002, 0, Some(21)),
        ("a from of -1 is 0xFFFF", 3, -1, 0, None),
        ("a cell of 0 is none", 3, 2, 2, None),
        ("a negative cell whole", 3, 1, 0, Some(-5)),
    ];
    for (name, rows, from, to, animation) in cases {
        assert_eq!(get_transition_animation(rows, from, to, cell), animation, "{}", name);
    }
    assert_eq!(
        get_transition_animation(i32::MAX, -1, 0, |_, _| Some(7)),
        Some(7),
        "0xFFFF below the rows"
    );
}
