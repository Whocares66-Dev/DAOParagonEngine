use super::test_support::{actions, with_states};
use crate::world::objects::plot_actions::PlotActions;

/// An action shown in slot 0 with state 1, count 2 and flagged Updated: what a load reads over.
fn shown_action() -> PlotActions {
    let mut a = actions();
    a.set_set(1);
    a.set_state(1, 1);
    a.set_plot_action_count(1, 2);
    a
}

/// ArmyControl::ReadFromSave (0x006FDCF0) skips missing IDs and keeps reading.
#[test]
fn saved_actions_on_either_side_of_an_unknown_id_are_restored() {
    let mut a = actions();
    a.army_control_read_from_save(&[[1, 1, 4, 0], [9, 1, 3, 1], [2, 2, 7, 1]], true, 0);
    assert!(a.info(9).is_none());
    for (id, state, count, updated) in [(1, 1, 4, false), (2, 2, 7, true)] {
        assert_eq!(a.get_plot_action_state(id), state);
        assert_eq!(a.get_plot_action_count(id), count);
        assert_eq!(a.info(id).unwrap().updated, updated);
    }
}

/// ArmyControl::ReadFromSave (0x006FDCF0) restores Enabled, reads the low byte
/// of the current set (0x006FDDE1), then rebuilds the bar from the restored states.
#[test]
fn saved_set_selects_the_restored_actions_in_table_order() {
    let mut a = with_states(&[(1, 1)]);
    let restored = [[3, 1, 0, 0], [1, 2, 0, 0], [2, 0, 0, 0], [5, 1, 0, 0]];
    for (rows, enabled, saved, set, shown, new_set) in [
        (&[][..], false, 0, 0, vec![], false),
        (&[][..], true, 0x101, 1, vec![1, 0, 0, 0, 0], true),
        (&[[1, 1, 0, 0]][..], false, 0, 0, vec![], true),
        (&restored[..], true, 1, 1, vec![1, 3, 0, 0, 0], true),
    ] {
        a.army_control_read_from_save(rows, enabled, saved);
        assert_eq!((a.enabled, a.set, a.new_set), (enabled, set, new_set), "set {saved}");
        assert_eq!(a.shown_ids(), shown, "set {saved}");
    }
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

/// ArmyInfo::ReadFromSave (0x006FD0B0) overwrites state and count independently,
/// including zeroes. The state is a UInt16 and the count a signed dword.
#[test]
fn saved_state_and_count_replace_previous_values() {
    let mut a = shown_action();
    for (state, count) in [(2, 2), (0, 2), (1, 7), (1, 0), (65535, -7)] {
        a.read_from_save(1, state, count, None);
        assert_eq!(a.get_plot_action_state(1), state);
        assert_eq!(a.get_plot_action_count(1), count);
    }
}

/// 0x006FD0F0 stores the state with none of SetPlotActionState's work (0x006FD150): a state 1 read over 0 flags
/// nothing Updated, and 0 read over a shown action leaves its slot as it was.
#[test]
fn read_from_save_0x006fd0b0_does_none_of_set_plot_action_states_work() {
    let mut a = actions();
    a.set_set(1);
    a.read_from_save(1, 1, 0, None);
    assert!(!a.info(1).unwrap().updated, "no Updated from the state");
    assert_eq!(a.shown_ids(), [0; 5], "no slot taken");
    let mut b = shown_action();
    b.read_from_save(1, 0, 2, None);
    assert_eq!(b.shown_ids()[0], 1, "the slot is not emptied");
}

/// 0x006FD10E to 0x006FD144: a saved Updated byte sets the flag to it, 0 clearing it; with no field the flag stays.
#[test]
fn read_from_save_0x006fd0b0_updated_is_set_only_where_saved() {
    let mut a = shown_action();
    a.read_from_save(1, 1, 2, None);
    assert!(a.info(1).unwrap().updated, "no field: the flag stays");
    a.read_from_save(1, 1, 2, Some(false));
    assert!(!a.info(1).unwrap().updated, "a saved 0 clears it");
    a.read_from_save(1, 1, 2, Some(true));
    assert!(a.info(1).unwrap().updated, "a saved non-zero sets it");
}
