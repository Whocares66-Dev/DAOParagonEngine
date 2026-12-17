use super::test_support::three;
use crate::math::Vec3;
use crate::world::objects::plot_actions::handle_message_use_plot_action_message;

/// A world for `HandleMessage_UsePlotActionMessage` (0x006FC480): a creature controlled in the area, and the shown
/// list [3, 0, 7, 0, 0].
fn clicking() -> (crate::world::World, u32, u32) {
    let (mut w, area) = crate::test_support::world();
    let hero = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    w.party_state_mut().selection.put(&[hero]);
    let a = &mut w.plots_mut().actions;
    a.load_table([(3, 1), (5, 1), (7, 1)]);
    a.set_set(1);
    for id in [3, 5, 7] {
        a.set_state(id, 1);
    }
    a.set_state(5, 0);
    (w, hero, area)
}

/// ArmyControl::HandleMessage (0x006FC480) uses the default ArmyInfo for a padded slot
/// (0x006FDB40). ScriptConstants.h gives EVENT_TYPE_USE_PLOTACTION as 68. The target
/// stays invalid from CScriptEvent's constructor (0x0069BAC0).
#[test]
fn clicks_send_the_slot_action_from_the_controlled_creature() {
    let (w, hero, area) = clicking();
    for (slot, action) in [(0, 3), (1, 0), (2, 7)] {
        let (to, event) = handle_message_use_plot_action_message(&w, slot).unwrap();
        assert_eq!(to, area);
        assert_eq!(event.kind, 68);
        assert_eq!(event.creator, hero);
        assert_eq!(event.target, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(event.data.ints(), [action], "slot {slot}");
    }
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

/// ArmyControl::HandleMessage (0x006FC480) needs a controlled creature and
/// an in-range slot. Set 0 clears the list, so it has no slot at index 0.
#[test]
fn missing_creature_or_slot_sends_nothing() {
    for (controlled, hide, slot) in [(true, false, 5), (true, true, 0), (false, false, 0)] {
        let (mut w, _, _) = clicking();
        if hide {
            w.plots_mut().actions.set_set(0);
        }
        if !controlled {
            w.party_state_mut().selection.put(&[]);
        }
        assert!(handle_message_use_plot_action_message(&w, slot).is_none());
    }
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
