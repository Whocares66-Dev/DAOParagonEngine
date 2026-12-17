use crate::scripting::event_types::plot_action;

/// `ArmyControl::HandleMessage_UsePlotActionMessage` 0x006FC480: a click on the bar's slot `slot`. With a controlled
/// creature (`GetControlledCreature`, 0x006FC4B5) and a slot of the shown list (ArmyControl +0x68; a slot past its end
/// reads the null default, 0x006FC4DD, which the null test at 0x006FC4ED sends nothing for), the receiver it is
/// delivered to at once (the creature's area, creature+0x254, 0x006FC4F7) and the event (`plot_action::use_action`).
/// An empty slot of the five is not null: `SetPlotActionSet` (0x006FDB40) pads the list with the default action
/// (`ArmyInfo(0, 0)`), and `SetPlotActionState` (0x006FD150) writes it back on a removal, so a click on one sends the
/// event with the action id 0.
pub fn handle_message_use_plot_action_message(
    world: &crate::world::World,
    slot: usize,
) -> Option<(u32, crate::scripting::events::EventData)> {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    let area = world.place(controlled)?.area;
    let shown = &world.plots().actions;
    let row = *shown.shown.get(slot)?;
    let id = row.map_or(0, |r| shown.table[r].id);
    Some((area, plot_action::use_action(controlled, id)))
}
