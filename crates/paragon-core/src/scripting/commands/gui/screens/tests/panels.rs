use crate::gui::panels::openers::ScreenAsk;
use crate::scripting::commands::gui::tests_support::tests::{run_one_argument_in, st};
use crate::scripting::commands::names::{OPEN_STORE, SHOW_CRAFTING_GUI};
use crate::scripting::contract_tests::{Ran, call_counted};
use crate::scripting::value::Value::Int as I;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// ShowCraftingGUI (0x00663AB0) sends its skill to `HandleMessage_ShowCraftingGUIMessage` (0x0060B300), which makes
/// it the crafting scene's Skill (0x0060B34D): the message carries it. A skill of 0 sends no message (`JZ` at
/// 0x00663B1C); an earlier one stands. Either way the command answers 0 (`XOR EAX, EAX` at 0x00663B66) and pushes
/// nothing for the script.
#[test]
fn show_crafting_gui_0x00663ab0_sends_the_skill_but_not_zero() {
    let mut w = World::default();
    for skill in [0, 3, 0] {
        let (result, stack) = run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[I(skill)]);
        assert!(result.is_ok(), "skill {skill}");
        assert!(stack.is_empty(), "skill {skill}");
        if w.interface().screen_asks.is_empty() {
            assert_eq!(skill, 0, "a skill of 0 alone sends nothing");
        }
    }
    assert_eq!(w.interface().screen_asks, [ScreenAsk::Crafting { skill: 3 }]);
}

/// ShowCraftingGUI (0x00663AB0): StackPopInteger failing (a cell that is no int, or none) returns -639
/// (0x00663AFE), failing the script, before any message is sent.
#[test]
fn show_crafting_gui_0x00663ab0_fails_the_script_without_an_int() {
    let mut w = World::default();
    for cells in [vec![], vec![Value::Float(5.0)], vec![st("5")]] {
        assert!(
            run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &cells).0.is_err(),
            "{cells:?}"
        );
    }
    assert!(w.interface().screen_asks.is_empty());
}

/// Runs 5 then `cell` then OpenStore then `Retn` in `w`.
fn open_store_run(w: &mut World, cell: Value) -> Ran {
    call_counted(w, OBJECT_INVALID, OPEN_STORE, 1, &[cell, I(5)])
}

fn add_object(w: &mut World, kind: ObjectType) -> u32 {
    let module = w.module();
    w.add(kind, "o", "o", module, crate::math::Vec3::ZERO)
}

/// `ScriptCommand::OPENSTORE` 0x0065A8B0: a store (its virtual +0x50 answers the store) is sent OpenStoreMessage
/// (`Messages::Send` at 0x0065A945), whose handler (0x007EB9D0) binds it to the `Store` token and asks for the
/// full-screen `Store` GUI: the store screen opens over that store.
#[test]
fn open_store_0x0065a8b0_opens_the_store_screen_over_a_store() {
    let mut w = World::default();
    let store = add_object(&mut w, ObjectType::Store);
    let ran = open_store_run(&mut w, Value::Object(store));
    assert!(ran.ok());
    assert_eq!(w.interface().store, Some(store));
    assert_eq!(ran.printed, ["gui: store"]);
}

/// `Store::HandleMessage_OpenStoreMessage` 0x007EB9D0: the `Store` token is bound to each store sent the message,
/// unconditionally (`TokenManager::SetObject` at 0x007EBA41 overwrites), so a second store opened replaces the
/// first. It asks for the full-screen `Store` GUI at every message (`SetFullScreenGUIMessage("Store")` sent at
/// 0x007EBA9F, no test before it): opening the store already bound asks again, still over that store.
#[test]
fn handle_message_open_store_message_0x007eb9d0_binds_the_token_and_asks_each_time() {
    let mut w = World::default();
    let first = add_object(&mut w, ObjectType::Store);
    let second = add_object(&mut w, ObjectType::Store);
    // The token follows the last store sent the message, the first again at the end.
    for store in [first, first, second, first] {
        let ran = open_store_run(&mut w, Value::Object(store));
        assert!(ran.ok());
        assert_eq!(w.interface().store, Some(store));
        assert_eq!(ran.printed, ["gui: store"]);
    }
}

/// OpenStore (0x0065A8B0) opens a screen only when the object resolves to a store (0x0065A921).
#[test]
fn open_store_ignores_missing_destroyed_and_non_store_objects() {
    let mut w = World::default();
    let store = add_object(&mut w, ObjectType::Store);
    let chest = add_object(&mut w, ObjectType::Placeable);
    let gone = add_object(&mut w, ObjectType::Store);
    w.destroy(gone);
    for o in [w.hero(), chest, OBJECT_INVALID, 0x7FFF_0000, gone] {
        let ran = open_store_run(&mut w, Value::Object(o));
        assert!(ran.ok(), "{o:#x}");
        assert_eq!(ran.stack, [I(5)], "{o:#x}");
        assert!(ran.printed.is_empty());
        assert_eq!(w.interface().store, None, "{o:#x}");
    }
    for o in [store, w.hero(), chest] {
        assert_eq!(open_store_run(&mut w, Value::Object(o)).stack, [I(5)]);
        assert_eq!(w.interface().store, Some(store));
    }
}

/// A cell that is no object (`StackPopObject` fails, `JNZ` at 0x0065A8E6 not taken) fails the command, -639
/// (0x0065A8E8), before anything is looked up: nothing opens.
#[test]
fn open_store_0x0065a8b0_a_cell_that_is_no_object_fails() {
    let mut w = World::default();
    for cell in [I(1), Value::Float(1.0), st("store")] {
        assert!(!open_store_run(&mut w, cell).ok());
        assert_eq!(w.interface().store, None);
    }
}
