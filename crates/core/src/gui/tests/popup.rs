//! Tests of ShowPopup and the physics-controller and look-at properties.

use super::*;

/// ShowPopup (`ScriptCommand::SHOWPOPUP` 0x00663810) called with the five cells given, the message's on top (pushed
/// last), over `tables`: the run's stack, or the error the command failed with.
fn show_popup_over(
    world: &mut World,
    tables: &dyn crate::world::game::Data,
    cells: [Op; 5],
) -> Result<Vec<Value>, String> {
    let [message, kind, owner, input, default_input] = cells;
    let ops = vec![
        default_input,
        input,
        owner,
        kind,
        message,
        action(SHOW_POPUP, 5),
        Op::Retn,
    ];
    execute(world, Some(tables), ops).map(|(_, stack)| stack)
}

/// [`show_popup_over`] the tables [`popup_labels`] gives.
fn show_popup(world: &mut World, cells: [Op; 5]) -> Result<Vec<Value>, String> {
    show_popup_over(world, &popup_labels(), cells)
}

/// 0x00663A78: the command returns 0 with no push, so a box shown leaves the script's stack as it was.
#[test]
fn showpopup_0x00663810_pushes_nothing_when_it_shows_a_box() {
    let mut world = World::default();
    let stack = show_popup(&mut world, [int(7), int(1), object(OBJECT_INVALID), int(0), int(0)]).unwrap();
    assert!(stack.is_empty(), "{stack:?}");
    assert!(world.interface().popup_pending.is_some());
}

/// 0x00663946 and 0x00606BEB: the label ShowPopup tests is the row's Button1 (its hash 0x335F4422), not the message: a
/// row whose Button1 the talk table lacks gives no box though its message is there, and a row the table lacks reads the
/// out value's zero (0x0066394E), which resolves only where the talk table has string 0.
#[test]
fn showpopup_0x00663810_tests_the_rows_first_button_label() {
    use crate::test_support::{Fixture, Strings, TableRows};
    let button1 = crate::gui::panels::popup::BUTTON_COLUMNS[0];
    let popups = crate::gui::panels::popup::POPUPS_TABLE;
    let tables = |strings: Strings| {
        Fixture::default()
            .tables(
                TableRows::default()
                    .int(popups, button1, 1, 50)
                    .int(popups, button1, 2, 60),
            )
            .strings(strings)
    };
    let cells = |kind| [int(7), int(kind), object(OBJECT_INVALID), int(0), int(0)];
    for (strings, kind, shown) in [
        (Strings::default().string(7, "Leave?").string(60, "Yes"), 1, false),
        (Strings::default().string(50, "Yes"), 1, true),
        (Strings::default().string(7, "Leave?"), 3, false),
        (Strings::default().string(0, ""), 3, true),
    ] {
        let mut world = World::default();
        show_popup_over(&mut world, &tables(strings), cells(kind)).unwrap();
        assert_eq!(world.interface().popup_pending.is_some(), shown, "row {kind}");
    }
}

/// 0x00663856, 0x00663874, 0x00663888, 0x006638AE, 0x006638CB: the message, the type (its popups row), the owner, the
/// input flag and the default input popped in that order, the box carrying each.
#[test]
fn showpopup_0x00663810_pops_message_type_owner_flag_and_default_in_order() {
    let mut world = World::default();
    let owner = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
    show_popup(&mut world, [int(7), int(2), object(owner), int(1), int(9)]).unwrap();
    assert_eq!(
        world.interface().popup_pending,
        Some(Popup {
            message: 7,
            kind: 2,
            owner,
            input: true,
            default_input: 9,
            notice: None,
            argument: None,
        })
    );
}

/// 0x006638D4: a type of 0 jumps to the return of 0: no box, and the command succeeds with nothing pushed.
#[test]
fn showpopup_0x00663810_type_0_shows_nothing() {
    let mut world = World::default();
    let stack = show_popup(&mut world, [int(7), int(0), object(OBJECT_INVALID), int(0), int(0)]).unwrap();
    assert!(stack.is_empty(), "{stack:?}");
    assert_eq!(world.interface().popup_pending, None);
}

/// 0x00663A5F: any type but 0, a negative one too, asks the GUI system for its box.
#[test]
fn showpopup_0x00663810_a_nonzero_type_asks_for_its_box() {
    for kind in [1, 3, -1] {
        let mut world = World::default();
        show_popup(&mut world, [int(7), int(kind), object(OBJECT_INVALID), int(0), int(0)]).unwrap();
        assert_eq!(
            world.interface().popup_pending.as_ref().map(|p| p.kind),
            Some(kind),
            "type {kind}"
        );
    }
}

/// 0x00663919..0x00663924: the input flag is `SETNZ`, so any non-zero int turns the field on.
#[test]
fn showpopup_0x00663810_the_input_flag_is_any_nonzero() {
    for (flag, on) in [(1, true), (5, true), (-1, true), (0, false)] {
        let mut world = World::default();
        show_popup(&mut world, [int(7), int(1), object(OBJECT_INVALID), int(flag), int(0)]).unwrap();
        assert_eq!(
            world.interface().popup_pending.as_ref().map(|p| p.input),
            Some(on),
            "flag {flag}"
        );
    }
}

/// The jumps to 0x0066385F (-639): a cell of the wrong kind in any of the five places fails the command, and no box is
/// shown.
#[test]
fn showpopup_0x00663810_a_cell_of_the_wrong_kind_fails_and_shows_nothing() {
    for wrong in 0..5 {
        let mut world = World::default();
        let mut cells = [int(7), int(1), object(OBJECT_INVALID), int(0), int(0)];
        cells[wrong] = s("x");
        let result = show_popup(&mut world, cells);
        assert!(result.is_err(), "argument {wrong}");
        assert_eq!(world.interface().popup_pending, None, "argument {wrong}");
    }
}

/// `ScriptCommand::SetObjectProperty` (0x0066BE50), case 0x347: the controller's interaction count is set to 1 when
/// enabling (0x0066C072) and 0 when not (0x0066C08D), whether or not the creature has PHYSICS_DISABLED to write.
#[test]
fn set_object_property_0x0066be50_physics_controller_sets_the_interaction_count() {
    let mut world = World::default();
    let c = physics_creature(&mut world);
    crate::test_support::call(&mut world, c, SET_PHYSICS_CONTROLLER, &[O(c), I(0)]);
    assert_eq!(crate::ai::movement::interaction_count(&world, c), 0);
    assert_eq!(
        world.script_state(c).unwrap().locals.ints.get(PHYSICS_DISABLED),
        None,
        "never created"
    );
    crate::test_support::call(&mut world, c, SET_PHYSICS_CONTROLLER, &[O(c), I(7)]);
    assert_eq!(crate::ai::movement::interaction_count(&world, c), 1);
}

/// PHYSICS_DISABLED is written as whether the int is 0 (`SETZ` at 0x0066C025) where the creature has it; enabling a
/// creature it kept from a controller leaves it one (`CreatePhysicsController` at 0x0066C06D:
/// `placement::has_controller`).
#[test]
fn set_object_property_0x0066be50_physics_controller_enabling_gives_the_creature_a_controller() {
    let mut world = World::default();
    let c = physics_creature(&mut world);
    world
        .script_state_mut(c)
        .unwrap()
        .locals
        .ints
        .insert(PHYSICS_DISABLED.to_owned(), 1);
    assert!(!crate::world::placement::has_controller(
        &world,
        &crate::game::NoTables,
        c
    ));
    crate::test_support::call(&mut world, c, SET_PHYSICS_CONTROLLER, &[O(c), I(1)]);
    assert_eq!(
        world.script_state(c).unwrap().locals.ints.get(PHYSICS_DISABLED),
        Some(&0)
    );
    assert!(crate::world::placement::has_controller(
        &world,
        &crate::game::NoTables,
        c
    ));
    crate::test_support::call(&mut world, c, SET_PHYSICS_CONTROLLER, &[O(c), I(0)]);
    assert_eq!(
        world.script_state(c).unwrap().locals.ints.get(PHYSICS_DISABLED),
        Some(&1)
    );
    assert!(!crate::world::placement::has_controller(
        &world,
        &crate::game::NoTables,
        c
    ));
}

/// Case 0x347 is the creature cast's: a placeable's count and locals are left as they are.
#[test]
fn set_object_property_0x0066be50_physics_controller_leaves_a_placeable() {
    let mut world = World::default();
    let p = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
    world
        .script_state_mut(p)
        .unwrap()
        .locals
        .ints
        .insert(PHYSICS_DISABLED.to_owned(), 0);
    crate::test_support::call(&mut world, p, SET_PHYSICS_CONTROLLER, &[O(p), I(0)]);
    assert_eq!(
        world.script_state(p).unwrap().locals.ints.get(PHYSICS_DISABLED),
        Some(&0)
    );
    assert!(world.creature(p).is_none_or(|c| c.controller.included.is_none()));
}

/// Case 0x325: the look-at asked enabled for any non-zero int (`SETNZ` at 0x0066BFDF), disabled for 0.
#[test]
fn set_object_property_0x0066be50_look_at_enabled_is_a_flag() {
    use crate::scripting::commands::names::SET_LOOK_AT_ENABLED;

    let mut world = World::default();
    let c = physics_creature(&mut world);
    crate::test_support::call(&mut world, c, SET_LOOK_AT_ENABLED, &[O(c), I(5)]);
    crate::test_support::call(&mut world, c, SET_LOOK_AT_ENABLED, &[O(c), I(0)]);
    assert_eq!(crate::test_support::asked_written(&world), [(c, true), (c, false)]);
}

/// Case 0x325 is the creature cast's (slot 0x10 at 0x0066BEB8, `JZ` at 0x0066BEC2): on a placeable or an item it falls
/// through to cases that do not take it, `CCCreature::SetLookAtEnabled` (0x0069EA50) is not reached, and the script
/// goes on.
#[test]
fn set_object_property_0x0066be50_look_at_enabled_asks_nothing_of_another_object() {
    use crate::scripting::commands::names::SET_LOOK_AT_ENABLED;
    let mut world = World::default();
    let c = physics_creature(&mut world);
    let p = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
    let i = world.add(ObjectType::Item, "i", "i", world.module(), Vec3::ZERO);
    for o in [p, i, OBJECT_INVALID] {
        for on in [1, 0] {
            assert!(crate::test_support::call(&mut world, c, SET_LOOK_AT_ENABLED, &[O(o), I(on)]).is_empty());
        }
    }
    assert!(crate::test_support::asked_written(&world).is_empty());
}

/// Case 0x148 into `CCCreatureStats::SetQuickslotBar` (0x00719AE0): a bar below 5 (signed, so a negative one too) other
/// than the current becomes current and marks the bars dirty; 5 or more is refused; a creature with no party data is
/// ignored.
#[test]
fn set_object_property_0x0066be50_quickslot_bar_takes_a_bar_below_5() {
    let mut world = World::default();
    let c = physics_creature(&mut world);
    let stranger = physics_creature(&mut world);
    world.interface_mut().quickbars.insert(c, Default::default());
    world.interface_mut().quickbars.get_mut(&c).unwrap().dirty = false;
    crate::test_support::call(&mut world, c, SET_QUICKSLOT_BAR, &[O(c), I(5)]);
    assert_eq!(world.interface().quickbars[&c].current, 0);
    assert!(!world.interface().quickbars[&c].dirty);
    crate::test_support::call(&mut world, c, SET_QUICKSLOT_BAR, &[O(c), I(4)]);
    assert_eq!(world.interface().quickbars[&c].current, 4);
    assert!(world.interface().quickbars[&c].dirty);
    crate::test_support::call(&mut world, c, SET_QUICKSLOT_BAR, &[O(c), I(-1)]);
    assert_eq!(world.interface().quickbars[&c].current, -1);
    crate::test_support::call(&mut world, c, SET_QUICKSLOT_BAR, &[O(stranger), I(2)]);
    assert!(!world.interface().quickbars.contains_key(&stranger));
}
