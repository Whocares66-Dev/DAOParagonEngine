use super::contract_tests::{call, party, set_entry};
use crate::scripting::commands::names::{
    GET_TACTIC_COMMAND, GET_TACTIC_COMMAND_ITEM_TAG, GET_TACTIC_COMMAND_PARAM, GET_TACTIC_CONDITION,
    GET_TACTIC_CONDITION_OBJECT, GET_TACTIC_TARGET_OBJECT, GET_TACTIC_TARGET_TYPE, IS_TACTIC_ENABLED, SET_NUM_TACTICS,
};
use crate::scripting::value::{OBJECT_INVALID, Value};
use Value::{Int as I, Object as O};

/// Every row getter counts rows from 1 (`EntryOf` 0x007ADCF0, the index less 1 unsigned): row 0, a row past the end
/// and an object with no tactics answer the getter's default, and each pushes one value.
#[test]
fn the_row_getters_count_from_1_and_answer_their_default_without_a_row() {
    let (mut w, hero, a, _) = party();
    set_entry(&mut w, a, 1, [1, 3, 10, 2, 0]);
    let getters: &[(u16, Value, Value)] = &[
        (GET_TACTIC_TARGET_TYPE, I(3), I(0)),
        (GET_TACTIC_CONDITION, I(10), I(0)),
        (GET_TACTIC_COMMAND, I(2), I(0)),
        (GET_TACTIC_COMMAND_PARAM, I(0), I(0)),
        (IS_TACTIC_ENABLED, I(1), I(0)),
        (GET_TACTIC_TARGET_OBJECT, O(0), O(0)),
        (GET_TACTIC_CONDITION_OBJECT, O(0), O(OBJECT_INVALID)),
        (
            GET_TACTIC_COMMAND_ITEM_TAG,
            Value::String("".into()),
            Value::String("".into()),
        ),
    ];
    let placeable = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "p",
        "p",
        OBJECT_INVALID,
        crate::math::Vec3::ZERO,
    );
    for (command, row_1, default) in getters {
        assert_eq!(
            call(&mut w, hero, *command, &[O(a), I(1)]),
            std::slice::from_ref(row_1),
            "{command} row 1"
        );
        for (who, index) in [(a, 0), (a, 5), (a, -1), (placeable, 1)] {
            assert_eq!(
                call(&mut w, hero, *command, &[O(who), I(index)]),
                std::slice::from_ref(default),
                "{command} {who} {index}"
            );
        }
    }
}

/// `SetNumTactics` (0x0066D600) pops its third argument only when the call has three: with two, the count is set
/// and no alert asked for.
#[test]
fn set_num_tactics_with_two_arguments_asks_for_no_alert() {
    let (mut w, hero, a, _) = party();
    assert_eq!(call(&mut w, hero, SET_NUM_TACTICS, &[O(a), I(8)]), []);
    assert!(w.told::<crate::gui::AlertRequest>().is_empty());
    assert_eq!(super::party_tactics::PartyTactics::of(&w, a).unwrap().rows().len(), 8);
}
