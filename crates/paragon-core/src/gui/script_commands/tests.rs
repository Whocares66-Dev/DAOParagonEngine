use crate::scripting::commands::gui::tests_support::tests::show_party_picker_gui;
use crate::scripting::value::Value;
use crate::scripting::value::Value::Int as I;

/// 0x007183A0's `SetGameMode(0xC, 0, 0)` (CALL 0x006414A0 at 0x007183B1) appends to the controller's stack, first
/// in first out: a request already filed stays ahead of the picker's.
#[test]
fn show_party_picker_message_0x007183a0_queues_behind_an_earlier_request() {
    use crate::gui::GameMode;
    let mut w = crate::world::World::default();
    w.set_game_mode(GameMode::Movie, false);
    let (ran, _, _) = show_party_picker_gui(&mut w, Vec::new());
    assert!(ran, "the command does not fail");
    assert_eq!(
        w.game_mode_controller()
            .requests()
            .iter()
            .map(|r| r.mode)
            .collect::<Vec<_>>(),
        [GameMode::Movie, GameMode::PartyPicker]
    );
}

/// A talk table holding the one string id 42.
fn talk() -> crate::test_support::Strings {
    crate::test_support::Strings::default().string(42, "Ostagar")
}

/// GetStringByStringId run over `cell`, with `data` as the tables: the run's result and the stack it leaves.
fn get_string_by_string_id(
    data: Option<&dyn crate::world::game::Data>,
    cell: Value,
) -> (Result<(), String>, Vec<Value>) {
    use crate::scripting::commands::names::GET_STRING_BY_STRING_ID;
    use crate::{
        scripting::machine::{Machine, Op, Script},
        world::World,
    };
    use std::sync::Arc;
    let mut w = World::default();
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(cell),
            Op::Action {
                command: GET_STRING_BY_STRING_ID,
                args: 1,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(&mut w);
    functions.game.tables = data.unwrap_or(&crate::game::NO_TABLES);
    let result = machine.run(&script, &mut functions).map_err(|e| e.to_string());
    (result, machine.stack().to_vec())
}

/// The id is looked up in the talk table (LocString 0x004D1C70, GetText 0x004D1EB0) and its text pushed
/// (StackPushString at 0x006506F7); the command answers 0 and the script goes on. An id the talk table lacks
/// (GetString fails, `JZ` at 0x004D1DBA) or no talk table at all (`JZ` at 0x004D1D9A) leaves the LocString's text
/// empty (0x004D1E49): the empty string is pushed and the script goes on.
#[test]
fn get_string_by_strid_0x00650680_pushes_the_talk_tables_text_or_empty_for_an_id_not_found() {
    let (result, stack) = get_string_by_string_id(Some(&talk()), I(42));
    assert!(result.is_ok());
    assert_eq!(stack, [Value::String("Ostagar".into())]);
    let (result, stack) = get_string_by_string_id(Some(&talk()), I(43));
    assert!(result.is_ok());
    assert_eq!(stack, [Value::String("".into())]);
    let (result, stack) = get_string_by_string_id(None, I(42));
    assert!(result.is_ok());
    assert_eq!(stack, [Value::String("".into())]);
}

/// A top cell that is no int fails StackPopInteger (`JNZ` at 0x006506C8 not taken): -639, the script fails and no
/// string is pushed.
#[test]
fn get_string_by_strid_0x00650680_fails_the_script_for_a_cell_not_an_int() {
    let (result, stack) = get_string_by_string_id(Some(&talk()), Value::Float(42.0));
    assert!(result.is_err());
    assert!(!stack.iter().any(|v| matches!(v, Value::String(_))));
}

/// abi_base (table 1) `AbilityType` for the clear's tests: 100 a talent, 101 a spell, 102 a skill, 103 an item
/// ability, 104 of type 5 (no vector of its own).
const CLEAR_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (1, "AbilityType", 100, crate::game::abilities::held::TALENT),
        (1, "AbilityType", 101, crate::game::abilities::held::SPELL),
        (1, "AbilityType", 102, crate::game::abilities::held::SKILL),
        (1, "AbilityType", 103, crate::game::abilities::held::ITEM),
        (1, "AbilityType", 104, 5),
    ],
    ..crate::test_support::Tables::NONE
};

/// CharGen_ClearAbilityList run by the hero over `cells` (after a 5 pushed below them) as an ACTION of
/// `cells.len()` arguments, with [`CLEAR_ROWS`]: whether it succeeded, and the stack it left.
fn clear_ability_list_run(w: &mut crate::world::World, cells: &[Value]) -> (bool, Vec<Value>) {
    use crate::scripting::commands::names::CHAR_GEN_CLEAR_ABILITY_LIST;
    use crate::scripting::machine::{Machine, Op, Script};
    let mut ops = vec![Op::Const(I(5))];
    ops.extend(cells.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action {
        command: CHAR_GEN_CLEAR_ABILITY_LIST,
        args: cells.len() as u8,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = w.hero();
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &CLEAR_ROWS;
    let ran = machine.run(&script, &mut f);
    (ran.is_ok(), machine.stack().to_vec())
}

/// An object of `kind` holding abilities 100 to 103 (talent, spell, skill, item).
fn holder(w: &mut crate::world::World, area: u32, kind: crate::world::state::object::ObjectType) -> u32 {
    let o = w.add(kind, "o", "o", area, crate::math::Vec3::ZERO);
    for a in [100, 101, 102, 103] {
        w.abilities_mut(o).unwrap().give_by_table(&CLEAR_ROWS, a);
    }
    o
}

fn held(w: &crate::world::World, o: u32) -> Vec<i32> {
    let mut v: Vec<i32> = w.abilities(o).unwrap().iter().copied().collect();
    v.sort_unstable();
    v
}

/// 0x0066A0D0 hands the kind (pushed at 0x0066A133) to `ForScript_CharGen_ClearAbilityList` (CALL 0x0071F160 at
/// 0x0066A141): kind 1 to 3 empties that vector alone (talents, spells, skills), the others kept.
#[test]
fn clear_ability_list_0x0066a0d0_kind_1_to_3_empties_that_vector() {
    use crate::game::abilities::held::{SKILL, SPELL, TALENT};
    for (kind, left) in [
        (TALENT, [101, 102, 103]),
        (SPELL, [100, 102, 103]),
        (SKILL, [100, 101, 103]),
    ] {
        let (mut w, area) = crate::test_support::world();
        let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
        let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(c), I(kind)]);
        assert!(ok);
        assert_eq!(held(&w, c), left, "kind {kind}");
    }
}

/// The object alone (`CMP argc,1 / JLE` at 0x0066A106): no kind popped, kind 0 (0x0066A0FE), the talents', spells'
/// and skills' vectors emptied, the item ability kept; the cell below is not taken for a kind. The command answers
/// 0 (`XOR EAX,EAX` at 0x0066A146) and pushes nothing: that cell stays.
#[test]
fn clear_ability_list_0x0066a0d0_without_a_kind_clears_as_kind_0() {
    let (mut w, area) = crate::test_support::world();
    let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
    let (ok, stack) = clear_ability_list_run(&mut w, &[Value::Object(c)]);
    assert!(ok);
    assert_eq!(stack, [I(5)], "the 5 below is not popped as the kind");
    assert_eq!(held(&w, c), [103]);
    let d = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
    let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(d), I(0)]);
    assert!(ok);
    assert_eq!(held(&w, d), [103], "an explicit 0 the same");
}

/// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066A12D): a placeable keeps its abilities, and an id with no
/// object or OBJECT_INVALID changes nothing; the command succeeds.
#[test]
fn clear_ability_list_0x0066a0d0_anything_not_a_creature_is_left_alone() {
    let (mut w, area) = crate::test_support::world();
    let p = holder(&mut w, area, crate::world::state::object::ObjectType::Placeable);
    let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
    for o in [p, crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000] {
        let (ok, stack) = clear_ability_list_run(&mut w, &[Value::Object(o), I(0)]);
        assert!(ok, "{o:#x}");
        assert_eq!(stack, [I(5)]);
    }
    assert_eq!(held(&w, p), [100, 101, 102, 103]);
    assert_eq!(held(&w, c), [100, 101, 102, 103]);
}

/// A first cell that is no object (`JNZ` at 0x0066A0EC not taken) fails the command, -639 (0x0066A0EE); with two
/// arguments, a kind that is no int (`JZ 0x0066A0EE` at 0x0066A11A) fails it the same; nothing removed.
#[test]
fn clear_ability_list_0x0066a0d0_a_first_cell_no_object_or_a_kind_no_int_fails() {
    let (mut w, area) = crate::test_support::world();
    let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
    let (ok, _) = clear_ability_list_run(&mut w, &[I(c as i32), I(0)]);
    assert!(!ok, "no object first");
    assert_eq!(held(&w, c), [100, 101, 102, 103]);
    let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(c), Value::Float(1.0)]);
    assert!(!ok, "no int kind");
    assert_eq!(held(&w, c), [100, 101, 102, 103]);
}

/// `ForScript_CharGen_ClearAbilityList` (0x0071F160): a kind of 4 or more, negative ones too (compared unsigned,
/// `JNC` at 0x0071F17C), leaves the loop's bounds at 0..0: nothing removed, the item abilities' kind 4 included.
#[test]
fn clear_ability_list_0x0071f160_a_kind_of_4_or_more_or_negative_clears_nothing() {
    use crate::game::abilities::held::ITEM;
    for kind in [ITEM, 5, -1] {
        let (mut w, area) = crate::test_support::world();
        let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
        let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(c), I(kind)]);
        assert!(ok);
        assert_eq!(held(&w, c), [100, 101, 102, 103], "kind {kind}");
    }
}

/// 0x0071F160's vectors are `GetAbilityVector`'s (0x007199D0 through the thunk called at 0x0071F190): an ability
/// whose type is outside 1 to 4 is held in the talents' vector, so kind 1 and kind 0 remove it and kind 3 does not.
#[test]
fn clear_ability_list_0x0071f160_a_type_past_4_is_in_the_talents_vector() {
    use crate::game::abilities::held::{SKILL, TALENT};
    for (kind, left) in [(TALENT, vec![101]), (0, vec![]), (SKILL, vec![101, 104])] {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        for a in [104, 101] {
            w.abilities_mut(c).unwrap().give_by_table(&CLEAR_ROWS, a);
        }
        let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(c), I(kind)]);
        assert!(ok);
        assert_eq!(held(&w, c), left, "kind {kind}");
    }
}

/// Each ability goes through `RemoveAbility` (CALL 0x0071EF00 at 0x0071F1D0, mode 1), which empties its slots on
/// the current quickbar (`RemoveQuickslotsFor` 0x0062BFA0); a kept ability's slot stays.
#[test]
fn clear_ability_list_0x0071f160_empties_the_removed_abilities_quickslots() {
    use crate::gui::quickbar::QuickSlot;
    let (mut w, area) = crate::test_support::world();
    let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
    let bar = w.interface_mut().quickbars.entry(c).or_default();
    bar.slots.insert((0, 0), QuickSlot::ability(100));
    bar.slots.insert((0, 1), QuickSlot::ability(103));
    let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(c), I(0)]);
    assert!(ok);
    let mut slots: Vec<_> = w.interface().quickbars[&c]
        .slots
        .iter()
        .map(|(k, s)| (*k, s.ability))
        .collect();
    slots.sort_unstable();
    assert_eq!(slots, [((0, 1), 103)]);
}
