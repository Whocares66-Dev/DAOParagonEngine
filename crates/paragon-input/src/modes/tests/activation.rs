use super::super::*;
use super::contexts::{context, contexts};

#[test]
fn the_explore_mode_takes_its_own_and_not_a_cutscenes() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    assert!(!modes.allows_text("SkipCutsceneMessage"));
    modes.activate(Slot::GameMode, Group::GameModeCutscene);
    assert!(modes.allows_text("SkipCutsceneMessage"));
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
}

/// `Activate` (0x00890CA0) stores only at +0xB0 indexed by the slot (0x00890D2A): the other slots and the set keep
/// what they hold.
#[test]
fn activate_changes_only_the_slot_it_is_given() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    modes.activate(Slot::Cursor, Group::CursorOverFriendlyNPC);
    modes.push(Group::Console);
    modes.activate(Slot::Interface, Group::TutorialActive);
    assert_eq!(modes.slot(Slot::Interface), Some(Group::TutorialActive.into()));
    assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeExplore.into()));
    assert_eq!(modes.slot(Slot::Cursor), Some(Group::CursorOverFriendlyNPC.into()));
    assert!(modes.is_pushed(Group::Console));
    modes.activate(Slot::GameMode, Group::GameModeCutscene);
    assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeCutscene.into()));
    assert_eq!(modes.slot(Slot::Interface), Some(Group::TutorialActive.into()));
    assert_eq!(modes.slot(Slot::Cursor), Some(Group::CursorOverFriendlyNPC.into()));
}

/// A group in the set is refused (the set's find at 0x00890CE9, JNZ 0x00890D07): the slot keeps the group it held
/// and the refused one stays in the set.
#[test]
fn activate_of_a_group_in_the_set_keeps_the_slots_group() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    modes.push(Group::GameModeCutscene);
    modes.activate(Slot::GameMode, Group::GameModeCutscene);
    assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeExplore.into()));
    assert!(modes.is_pushed(Group::GameModeCutscene));
    // Out of the set, the same call puts it in the slot.
    modes.pop(Group::GameModeCutscene);
    modes.activate(Slot::GameMode, Group::GameModeCutscene);
    assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeCutscene.into()));
}

/// `Deactivate` (0x00890DB0) empties a slot holding the group (compare 0x00890DEF, store of 0 at 0x00890DFF): its
/// rules no longer gate anything.
#[test]
fn deactivate_empties_the_slot_holding_the_group() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    modes.deactivate(Slot::GameMode, Group::GameModeExplore);
    assert_eq!(modes.slot(Slot::GameMode), None);
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
}

/// A slot holding another group, or none, keeps it (JNZ 0x00890DFD), even when the named group sits in another
/// slot.
#[test]
fn deactivate_keeps_a_slot_holding_another_group() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeCutscene);
    modes.activate(Slot::Interface, Group::GameModeExplore);
    modes.deactivate(Slot::GameMode, Group::GameModeExplore);
    assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeCutscene.into()));
    assert_eq!(modes.slot(Slot::Interface), Some(Group::GameModeExplore.into()));
    modes.deactivate(Slot::Cursor, Group::GameModeExplore);
    assert_eq!(modes.slot(Slot::Cursor), None);
    assert_eq!(modes.slot(Slot::Interface), Some(Group::GameModeExplore.into()));
}

/// Only the given slot changes (the store indexes +0xB0 by the slot); the set at +0xBC is never read or written.
#[test]
fn deactivate_leaves_the_other_slots_and_the_set() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    modes.activate(Slot::Interface, Group::TutorialActive);
    modes.activate(Slot::Cursor, Group::CursorOverFriendlyNPC);
    modes.push(Group::Console);
    modes.deactivate(Slot::Interface, Group::TutorialActive);
    assert_eq!(modes.slot(Slot::Interface), None);
    assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeExplore.into()));
    assert_eq!(modes.slot(Slot::Cursor), Some(Group::CursorOverFriendlyNPC.into()));
    assert!(modes.is_pushed(Group::Console));
    // Naming a group in the set leaves it there.
    modes.deactivate(Slot::Interface, Group::Console);
    assert!(modes.is_pushed(Group::Console));
}

/// `Pop` (0x0088F8B0) erases the group from the set (0x00826850 at 0x0088F913): it is not pushed after, and its
/// rules no longer count in the walk.
#[test]
fn pop_takes_a_pushed_group_out_of_the_set() {
    let (mut modes, [a]) = contexts::<1>();
    modes.push(a);
    assert!(modes.allows_text("AMessage"));
    modes.pop(a);
    assert!(!modes.is_pushed(a));
    assert!(!modes.allows_text("AMessage"));
}

/// A group not in the set is not found (0x00512A10 gives the end) and nothing is erased (0x0088F90E): the groups
/// pushed stay on.
#[test]
fn pop_of_a_group_not_in_the_set_changes_nothing() {
    let (mut modes, [a, b]) = contexts::<2>();
    modes.push(a);
    modes.pop(b);
    assert!(modes.is_pushed(a));
    assert!(!modes.is_pushed(b));
    assert!(modes.allows_text("AMessage"));
    // Popped twice: the second finds nothing.
    modes.pop(a);
    modes.pop(a);
    assert!(!modes.is_pushed(a));
}

/// `Pop` touches only the set (+0xBC), never a slot: a group the explore mode's slot holds stays on after its pop.
#[test]
fn pop_leaves_a_group_in_a_slot_on() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    modes.pop(Group::GameModeExplore);
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    let a = context(&mut modes, "AContext", "AMessage");
    modes.activate(Slot::Interface, a);
    modes.pop(a);
    assert!(modes.allows_text("AMessage"));
    // The slot still holds it, so a push is still refused (`Push` 0x00890D40).
    modes.push(a);
    assert!(!modes.is_pushed(a));
}

/// Only the group named is erased: the other groups in the set stay pushed and their rules still count.
#[test]
fn pop_takes_only_the_named_group() {
    let (mut modes, [a, b]) = contexts::<2>();
    modes.push(a);
    modes.push(b);
    modes.pop(a);
    assert!(!modes.allows_text("AMessage"));
    assert!(modes.is_pushed(b));
    assert!(modes.allows_text("BMessage"));
    modes.push(Group::EffectDisableInput);
    modes.push(Group::EffectDisableMovement);
    modes.pop(Group::EffectDisableInput);
    assert!(!modes.is_pushed(Group::EffectDisableInput));
    assert!(modes.is_pushed(Group::EffectDisableMovement));
}

/// The loop at 0x00890D83..0x00890D90 checks all three slots (+0xB0, +0xB4, +0xB8). A group in any of them is not
/// pushed, so emptying the slot turns it off.
#[test]
fn push_refuses_a_group_held_in_any_slot() {
    for slot in [Slot::GameMode, Slot::Interface, Slot::Cursor] {
        let mut modes = InputModes::default();
        modes.activate(slot, Group::GameModeExplore);
        modes.push(Group::GameModeExplore);
        assert!(!modes.is_pushed(Group::GameModeExplore), "{slot:?}");
        assert_eq!(modes.slot(slot), Some(Group::GameModeExplore.into()));
        modes.deactivate(slot, Group::GameModeExplore);
        assert!(!modes.allows_text("SaveGameMessage -1 2"), "{slot:?}");
    }
}

/// Otherwise the group goes into the set (`operator[]` 0x0051FE10 at 0x00890D99, the store at 0x00890D9E), and the
/// gate counts it as on. Another group in a slot does not block it, and the push leaves the slots as they were.
#[test]
fn push_puts_a_group_in_no_slot_into_the_set() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeCutscene);
    modes.push(Group::GameModeExplore);
    assert!(modes.is_pushed(Group::GameModeExplore));
    assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeCutscene.into()));
    modes.deactivate(Slot::GameMode, Group::GameModeCutscene);
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    assert_eq!(modes.slot(Slot::Interface), None);
    assert_eq!(modes.slot(Slot::Cursor), None);
}

/// The set is a map from the name to its group: pushing a group twice overwrites the one entry, so a single `Pop`
/// (0x0088F8B0) takes it off.
#[test]
fn push_twice_keeps_one_entry_and_one_pop_removes_it() {
    let mut modes = InputModes::default();
    modes.push(Group::GameModeExplore);
    modes.push(Group::GameModeExplore);
    modes.pop(Group::GameModeExplore);
    assert!(!modes.is_pushed(Group::GameModeExplore));
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
}
