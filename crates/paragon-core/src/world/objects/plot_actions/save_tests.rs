use super::test_support::{actions, with_states};
use crate::world::objects::plot_actions::{PLOT_ACTION_SLOTS, PlotActions};

/// An action shown in slot 0 with state 1, count 2 and flagged Updated: what a load reads over.
fn shown_action() -> PlotActions {
    let mut a = actions();
    a.set_set(1);
    a.set_state(1, 1);
    a.set_plot_action_count(1, 2);
    a
}

/// 0x006FDD84-0x006FDD94: a saved action of the list gets its state, count and Updated.
#[test]
fn army_control_read_from_save_0x006fdcf0_reads_an_action_of_the_list() {
    let mut a = actions();
    a.army_control_read_from_save(&[[2, 2, 7, 1]], true, 0);
    assert_eq!(a.get_plot_action_state(2), 2);
    assert_eq!(a.get_plot_action_count(2), 7);
    assert!(a.updated.contains(&2));
}

/// 0x006FDD8B: a saved action whose id the list lacks is passed by, nothing stored for it.
#[test]
fn army_control_read_from_save_0x006fdcf0_skips_an_id_the_list_lacks() {
    let mut a = actions();
    a.army_control_read_from_save(&[[9, 1, 3, 1]], true, 0);
    assert!(!a.states.contains_key(&9));
    assert!(!a.counts.contains_key(&9));
    assert!(!a.updated.contains(&9));
}

/// 0x006FDD99-0x006FDD9E: every record is visited; one skipped does not end the loop.
#[test]
fn army_control_read_from_save_0x006fdcf0_reads_every_record_past_a_skipped_one() {
    let mut a = actions();
    a.army_control_read_from_save(&[[1, 1, 4, 0], [9, 1, 0, 0], [2, 2, 5, 0]], true, 0);
    assert_eq!(a.get_plot_action_count(1), 4);
    assert_eq!(a.get_plot_action_state(2), 2);
    assert_eq!(a.get_plot_action_count(2), 5);
}

/// 0x006FDDC0-0x006FDDD6: Enabled is the saved byte, false over the constructor's true.
#[test]
fn army_control_read_from_save_0x006fdcf0_enabled_is_the_saved_byte() {
    let mut a = actions();
    assert!(a.enabled);
    a.army_control_read_from_save(&[], false, 0);
    assert!(!a.enabled);
    a.army_control_read_from_save(&[], true, 0);
    assert!(a.enabled);
}

/// 0x006FDDE7: SetPlotActionSet runs after the actions are read, so the list shows the saved set's actions by the
/// states just read, in table order, padded, NewActionSet raised.
#[test]
fn army_control_read_from_save_0x006fdcf0_the_set_shows_the_read_states() {
    let mut a = with_states(&[]);
    a.army_control_read_from_save(&[[3, 1, 0, 0], [1, 2, 0, 0], [2, 0, 0, 0], [5, 1, 0, 0]], true, 1);
    assert_eq!(a.set, 1);
    assert_eq!(a.shown, [1, 3, 0, 0, 0]);
    assert_eq!(a.shown.len(), PLOT_ACTION_SLOTS);
    assert!(a.new_set);
}

/// 0x006FDDE7 with a saved 0: the set is 0 and the list empty, whatever was shown before.
#[test]
fn army_control_read_from_save_0x006fdcf0_set_0_shows_nothing() {
    let mut a = actions();
    a.set_state(1, 1);
    a.set_set(1);
    assert_eq!(a.shown, [1, 0, 0, 0, 0]);
    a.army_control_read_from_save(&[[1, 1, 0, 0]], true, 0);
    assert_eq!(a.set, 0);
    assert!(a.shown.is_empty());
}

/// 0x006FDDE1: the saved set is read as a byte (`GetUInt8`, `movzx eax, al`), so a set above 255 comes back as its
/// low byte.
#[test]
fn army_control_read_from_save_0x006fdcf0_reads_the_set_as_a_byte() {
    let mut a = with_states(&[(1, 1)]);
    a.army_control_read_from_save(&[], true, 0x101);
    assert_eq!(a.set, 1);
    assert_eq!(a.shown, [1, 0, 0, 0, 0]);
}

/// When a game is saved, the plot actions control shall write every action of its list in the list's order, one no
/// script has touched with the constructor's state 0, count -1 and no Updated. [ArmyControl::WriteToSave
/// 0x006FCAE0: the list 0x41CB sized to +0x58's count, element i its ArmyInfo; ArmyInfo::WriteToSave 0x006FC680;
/// ArmyInfo::ArmyInfo 0x006FCBD0]
#[test]
fn write_to_save_0x006fcae0_writes_every_action_in_the_lists_order() {
    let mut a = PlotActions::default();
    a.load_table([(7, 1), (2, 1), (5, 2)]);
    a.set_state(2, 1);
    a.set_plot_action_count(5, 4);
    assert_eq!(a.saved_army_infos(), [[7, 0, -1, 0], [2, 1, -1, 1], [5, 0, 4, 0]]);
}

/// 0x006FD0F0: the saved state is stored as it is, 0 included.
#[test]
fn read_from_save_0x006fd0b0_stores_the_saved_state() {
    let mut a = shown_action();
    a.read_from_save(1, 2, 2, None);
    assert_eq!(a.get_plot_action_state(1), 2);
    a.read_from_save(1, 0, 2, None);
    assert_eq!(a.get_plot_action_state(1), 0);
}

/// 0x006FD0F0 stores the state with none of SetPlotActionState's work (0x006FD150): a state 1 read over 0 flags
/// nothing Updated, and 0 read over a shown action leaves its slot as it was.
#[test]
fn read_from_save_0x006fd0b0_does_none_of_set_plot_action_states_work() {
    let mut a = actions();
    a.set_set(1);
    a.read_from_save(1, 1, 0, None);
    assert!(!a.updated.contains(&1), "no Updated from the state");
    assert_eq!(a.shown, [0; PLOT_ACTION_SLOTS], "no slot taken");
    let mut b = shown_action();
    b.read_from_save(1, 0, 2, None);
    assert_eq!(b.shown[0], 1, "the slot is not emptied");
}

/// 0x006FD10C: the saved count is stored as it is.
#[test]
fn read_from_save_0x006fd0b0_stores_the_saved_count() {
    let mut a = shown_action();
    a.read_from_save(1, 1, 7, None);
    assert_eq!(a.get_plot_action_count(1), 7);
    a.read_from_save(1, 1, 0, None);
    assert_eq!(a.get_plot_action_count(1), 0);
}

/// 0x006FD10E to 0x006FD144: a saved Updated byte sets the flag to it, 0 clearing it; with no field the flag stays.
#[test]
fn read_from_save_0x006fd0b0_updated_is_set_only_where_saved() {
    let mut a = shown_action();
    a.read_from_save(1, 1, 2, None);
    assert!(a.updated.contains(&1), "no field: the flag stays");
    a.read_from_save(1, 1, 2, Some(false));
    assert!(!a.updated.contains(&1), "a saved 0 clears it");
    a.read_from_save(1, 1, 2, Some(true));
    assert!(a.updated.contains(&1), "a saved non-zero sets it");
}
