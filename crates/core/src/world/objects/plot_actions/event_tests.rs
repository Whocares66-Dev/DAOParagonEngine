use super::test_support::three;
use crate::math::Vec3;
use crate::world::objects::plot_actions::events::USE_PLOT_ACTION;
use crate::world::objects::plot_actions::handle_message_use_plot_action_message;

/// A world for `HandleMessage_UsePlotActionMessage` (0x006FC480): a creature controlled in the area, and the shown
/// list [3, 0, 7, 0, 0].
fn clicking() -> (crate::world::World, u32, u32) {
    let (mut w, area) = crate::test_support::world();
    let hero = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    w.party_state_mut().selection.put(&[hero]);
    w.plots_mut().actions.shown = vec![3, 0, 7, 0, 0];
    (w, hero, area)
}

/// 0x006FC540: the event's type is 0x44.
#[test]
fn use_plot_action_message_0x006fc480_sends_event_0x44() {
    let (w, _, _) = clicking();
    let (_, e) = handle_message_use_plot_action_message(&w, 0).unwrap();
    assert_eq!(e.kind, USE_PLOT_ACTION);
}

/// 0x006FC52B-0x006FC535: the creator is the controlled creature's id.
#[test]
fn use_plot_action_message_0x006fc480_creator_is_the_controlled_creature() {
    let (w, hero, _) = clicking();
    let (_, e) = handle_message_use_plot_action_message(&w, 2).unwrap();
    assert_eq!(e.creator, hero);
}

/// 0x006FC4F2, 0x006FC538: int 0 is the slot's action id, the only int.
#[test]
fn use_plot_action_message_0x006fc480_int_0_is_the_slots_action() {
    let (w, _, _) = clicking();
    assert_eq!(
        handle_message_use_plot_action_message(&w, 0).unwrap().1.data.ints(),
        [3]
    );
    assert_eq!(
        handle_message_use_plot_action_message(&w, 2).unwrap().1.data.ints(),
        [7]
    );
}

/// The target is the constructor's invalid (0x0069BAC0); this function never sets it.
#[test]
fn use_plot_action_message_0x006fc480_target_left_invalid() {
    let (w, _, _) = clicking();
    let (_, e) = handle_message_use_plot_action_message(&w, 0).unwrap();
    assert_eq!(e.target, crate::scripting::value::OBJECT_INVALID);
}

/// 0x006FC4F7: the receiver is the controlled creature's area (creature+0x254), not the module or another area.
#[test]
fn use_plot_action_message_0x006fc480_goes_to_the_creatures_area() {
    let (mut w, hero, _) = clicking();
    let other = w.add(
        crate::world::state::object::ObjectType::Area,
        "b",
        "b",
        w.module(),
        Vec3::ZERO,
    );
    w.put_in_area(hero, other);
    let (to, _) = handle_message_use_plot_action_message(&w, 0).unwrap();
    assert_eq!(to, other);
}

/// When the player clicks an empty slot of the plot action bar, the army control shall immediately send the use
/// event with the action id 0, as for any slot of the list. [HandleMessage_UsePlotActionMessage 0x006FC480: the
/// test at 0x006FC4ED is of a null entry; SetPlotActionSet 0x006FDB40 pads the list with the default ArmyInfo(0,
/// 0)]
#[test]
fn a_click_on_an_empty_plot_action_slot_sends_the_event_with_action_0() {
    let (w, hero, _) = clicking();
    let (_, e) = handle_message_use_plot_action_message(&w, 1).expect("an event");
    assert_eq!((e.kind, e.creator, e.data.ints()), (USE_PLOT_ACTION, hero, &[0][..]));
}

/// 0x006FC4DD and 0x006FC4D1: a slot past the list's end, or a list with nothing in it (set 0), reads the null
/// default.
#[test]
fn use_plot_action_message_0x006fc480_slot_past_the_end_sends_nothing() {
    let (mut w, _, _) = clicking();
    assert!(handle_message_use_plot_action_message(&w, 5).is_none());
    w.plots_mut().actions.shown.clear();
    assert!(handle_message_use_plot_action_message(&w, 0).is_none());
}

/// 0x006FC4B5: no controlled creature sends nothing, whatever the slot holds.
#[test]
fn use_plot_action_message_0x006fc480_no_controlled_creature_sends_nothing() {
    let (mut w, _, _) = clicking();
    w.party_state_mut().selection.put(&[]);
    assert!(handle_message_use_plot_action_message(&w, 0).is_none());
}

/// The slot is read from the list `SetPlotActionState` (0x006FD150) keeps: an action turned off leaves the default
/// action in its slot (0x006FD2BC), so a click there sends the action id 0 and the next slot still sends its own
/// action (0x006FC4DF).
#[test]
fn use_plot_action_message_0x006fc480_reads_the_slots_as_set_plot_action_state_left_them() {
    let (mut w, _, _) = clicking();
    w.plots_mut().actions = three();
    w.plots_mut().actions.set_state(1, 1);
    w.plots_mut().actions.set_state(2, 1);
    w.plots_mut().actions.set_state(1, 0);
    assert_eq!(
        handle_message_use_plot_action_message(&w, 0).unwrap().1.data.ints(),
        [0]
    );
    assert_eq!(
        handle_message_use_plot_action_message(&w, 1).unwrap().1.data.ints(),
        [2]
    );
}
