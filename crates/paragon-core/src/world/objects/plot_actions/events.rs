/// The event type a click on a plot action sends (`HandleMessage_UsePlotActionMessage` 0x006FC480 sets +0x20 to 0x44).
pub(super) const USE_PLOT_ACTION: i32 = 0x44;

/// The event a click on plot action `id` sends (`ArmyControl::HandleMessage_UsePlotActionMessage` 0x006FC480): made by
/// the controlled creature (its object id, the attribute at creature+4, set at 0x006FC535), int 0 the action's id, the
/// target (+0x28) left invalid from the constructor. The caller delivers it at once to the creature's area
/// (creature+0x254).
pub fn use_plot_action_event(controlled: u32, id: i32) -> crate::scripting::events::EventData {
    let mut e = crate::scripting::events::EventData::new(USE_PLOT_ACTION);
    e.creator = controlled;
    e.data.set_ints(vec![id]);
    e
}

/// `ArmyControl::HandleMessage_UsePlotActionMessage` 0x006FC480: a click on the bar's slot `slot`. With a controlled
/// creature (`GetControlledCreature`, 0x006FC4B5) and a slot of the shown list (ArmyControl +0x68; a slot past its end
/// reads the null default, 0x006FC4DD, which the null test at 0x006FC4ED sends nothing for), the receiver it is
/// delivered to at once (the creature's area, creature+0x254, 0x006FC4F7) and the event ([`use_plot_action_event`]).
/// An empty slot of the five is not null: `SetPlotActionSet` (0x006FDB40) pads the list with the default action
/// (`ArmyInfo(0, 0)`), and `SetPlotActionState` (0x006FD150) writes it back on a removal, so a click on one sends the
/// event with the action id 0.
pub fn handle_message_use_plot_action_message(
    world: &crate::world::World,
    slot: usize,
) -> Option<(u32, crate::scripting::events::EventData)> {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    let area = world.place(controlled)?.area;
    let id = world.plots().actions.shown.get(slot).copied()?;
    Some((area, use_plot_action_event(controlled, id)))
}
