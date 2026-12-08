use super::super::*;

#[test]
fn create_context_makes_a_new_name_a_group_with_default_rules() {
    let mut modes = InputModes::default();
    assert_eq!(modes.named("InventoryContext"), None);
    let a = modes.create("InventoryContext");
    assert_eq!(modes.named("InventoryContext"), Some(a));
    // A new group (0x0088FBF0) bars nothing: beside the explore mode, the mode's text still goes through.
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    modes.push(a);
    assert!(modes.allows_text("SaveGameMessage -1 2"));
    // And it allows nothing: on alone, nothing goes through.
    modes.deactivate(Slot::GameMode, Group::GameModeExplore);
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
    assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
}

#[test]
fn create_context_keeps_a_named_group_as_it_is() {
    let mut modes = InputModes::default();
    let a = modes.create("InventoryContext");
    modes.allow_text(a, "SelectResponseMessage 3");
    assert_eq!(modes.create("InventoryContext"), a);
    modes.push(a);
    assert!(modes.allows_text("SelectResponseMessage 3"));
    // A built-in group's name keeps its rules too.
    assert_eq!(modes.create("GameModeExplore"), Group::GameModeExplore.into());
    modes.pop(a);
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    assert!(modes.allows_text("SaveGameMessage -1 2"));
}

#[test]
fn create_context_names_the_group_by_its_argument_exactly() {
    let mut modes = InputModes::default();
    let a = modes.create("PopupContext");
    let b = modes.create("PopupContext2");
    let c = modes.create("popupcontext");
    assert_ne!(a, b);
    assert_ne!(a, c);
    assert_ne!(b, c);
    assert_eq!(modes.named("PopupContext"), Some(a));
    assert_eq!(modes.named("popupcontext"), Some(c));
}

/// A context that allows its own text alone, so the text says whether it is on.
pub(super) fn context(modes: &mut InputModes, name: &str, text: &str) -> GroupId {
    let g = modes.create(name);
    modes.allow_text(g, text);
    g
}

/// The modes with `N` such contexts, AContext allowing AMessage, BContext BMessage and on.
pub(super) fn contexts<const N: usize>() -> (InputModes, [GroupId; N]) {
    let mut modes = InputModes::default();
    let groups = std::array::from_fn(|i| {
        let letter = char::from(b'A' + i as u8);
        context(&mut modes, &format!("{letter}Context"), &format!("{letter}Message"))
    });
    (modes, groups)
}

/// `VectorIndexOf` (0x0051F550) finds a name's first place from the bottom (0x004C53C0): `PopContext` cuts there,
/// so a context pushed twice is popped with all above its lower copy, and the slot is emptied.
#[test]
fn pop_context_cuts_at_the_lowest_copy_of_the_name() {
    let (mut modes, [_, _]) = contexts::<2>();
    modes.push_context("AContext");
    modes.push_context("BContext");
    modes.push_context("AContext");
    modes.pop_context("AContext");
    assert!(!modes.allows_text("AMessage"));
    assert!(!modes.allows_text("BMessage"));
    // The stack is empty: a push of b alone puts it, and its pop empties the slot.
    modes.push_context("BContext");
    assert!(modes.allows_text("BMessage"));
    modes.pop_context("BContext");
    assert!(!modes.allows_text("BMessage"));
}

/// A name not on the stack, the stack empty included, is not found (-1, 0x0051F5A7): `PopContext` changes nothing,
/// not even a slot holding that group.
#[test]
fn pop_context_of_a_name_not_on_the_stack_changes_nothing() {
    let (mut modes, [a, _]) = contexts::<2>();
    modes.activate(Slot::Interface, a);
    modes.pop_context("AContext");
    assert!(modes.allows_text("AMessage"));
    modes.push_context("BContext");
    modes.pop_context("AContext");
    assert!(modes.allows_text("BMessage"));
    modes.push_context("BContext");
    assert!(modes.allows_text("BMessage"));
}

/// The name must be equal whole (`std::operator==` in 0x004C53C0): one that is a prefix of the context's is another
/// group, not found on the stack.
#[test]
fn pop_context_finds_only_the_whole_name() {
    let mut modes = InputModes::default();
    let long = context(&mut modes, "PopupContext", "PopupMessage");
    let short = modes.create("Popup");
    assert_ne!(short, long);
    assert_eq!(modes.named("popupcontext"), None);
    modes.push_context("PopupContext");
    modes.pop_context("Popup");
    assert!(modes.allows_text("PopupMessage"));
    modes.pop_context("PopupContext");
    assert!(!modes.allows_text("PopupMessage"));
}

/// `EraseVectorRange` (0x0051F910), called by `PopContext` with the count to the end (0x0051FADF), takes the popped
/// context and every one above it: a context above it is not on the stack after, so its own pop changes nothing.
#[test]
fn pop_context_erases_the_context_and_all_above_it() {
    let (mut modes, [_, _, _]) = contexts::<3>();
    modes.push_context("AContext");
    modes.push_context("BContext");
    modes.push_context("CContext");
    modes.pop_context("BContext");
    assert!(modes.allows_text("AMessage"));
    assert!(!modes.allows_text("BMessage"));
    assert!(!modes.allows_text("CMessage"));
    modes.pop_context("CContext");
    assert!(modes.allows_text("AMessage"));
}

/// The contexts under the popped one stay in their order: the one just under it is the top, put in the slot, and
/// the next pop goes down to the one under that.
#[test]
fn pop_context_keeps_the_contexts_below_in_order() {
    let mut modes = InputModes::default();
    for (name, text) in [
        ("AContext", "AMessage"),
        ("BContext", "BMessage"),
        ("CContext", "CMessage"),
        ("DContext", "DMessage"),
    ] {
        context(&mut modes, name, text);
        modes.push_context(name);
    }
    modes.pop_context("CContext");
    assert!(modes.allows_text("BMessage"));
    assert!(!modes.allows_text("AMessage"));
    assert!(!modes.allows_text("DMessage"));
    modes.pop_context("BContext");
    assert!(modes.allows_text("AMessage"));
    assert!(!modes.allows_text("BMessage"));
}

/// A pop from the bottom (index 0) empties the stack (0x0051FAE8 erases from it to the end), and with the stack
/// empty only the popped name's group is taken from the slot (`Deactivate` 0x00890DB0 clears the slot only when it
/// holds that group): a context pushed above it keeps its group in the slot, though its name is gone, so its own
/// pop changes nothing. A later push starts alone, and its pop empties the slot. The stack empty after the cut,
/// `Deactivate` (0x00890DB0) takes the popped name's group only: a group a name above it put in the slot stays
/// there, and is off the stack, so its own pop changes nothing.
#[test]
fn pop_context_from_the_bottom_empties_the_stack() {
    let (mut modes, [_, _, _]) = contexts::<3>();
    modes.push_context("AContext");
    modes.push_context("BContext");
    modes.pop_context("AContext");
    assert!(!modes.allows_text("AMessage"));
    assert!(
        modes.allows_text("BMessage"),
        "B's group stays: Deactivate takes only A's"
    );
    modes.pop_context("BContext");
    assert!(
        modes.allows_text("BMessage"),
        "B's name was erased with A's: its pop finds nothing"
    );
    modes.push_context("CContext");
    assert!(modes.allows_text("CMessage"));
    modes.pop_context("CContext");
    assert!(!modes.allows_text("AMessage"));
    assert!(!modes.allows_text("BMessage"));
    assert!(!modes.allows_text("CMessage"));
}

/// `PopContext` (0x0051FA40) puts the new top's group in the slot by `Activate` (0x00890CA0), which refuses a group
/// in the set: then the slot keeps what it held, the popped context's group.
#[test]
fn pop_context_puts_the_new_top_in_the_slot_unless_it_is_in_the_set() {
    let (mut modes, [a, _]) = contexts::<2>();
    modes.push_context("AContext");
    modes.push_context("BContext");
    modes.pop_context("BContext");
    assert!(modes.allows_text("AMessage"));
    assert!(!modes.allows_text("BMessage"));
    modes.push_context("BContext");
    modes.push(a);
    modes.pop_context("BContext");
    assert!(modes.allows_text("BMessage"));
}

/// The stack holds names (`PushContext` 0x005205A0 pushes before any lookup): a name no group has changes no slot,
/// yet it is on the stack and its pop cuts what is above it.
#[test]
fn pop_context_of_a_name_no_group_has_still_cuts_the_stack() {
    let (mut modes, [_, _]) = contexts::<2>();
    modes.push_context("AContext");
    modes.push_context("GhostContext");
    assert!(modes.allows_text("AMessage"));
    modes.push_context("BContext");
    modes.pop_context("GhostContext");
    assert!(modes.allows_text("AMessage"));
    assert!(!modes.allows_text("BMessage"));
    // At the bottom: its pop empties the stack and deactivates nothing, so the group above stays in the slot and is
    // off the stack.
    modes.pop_context("AContext");
    modes.push_context("GhostContext");
    modes.push_context("BContext");
    modes.pop_context("GhostContext");
    assert!(modes.allows_text("BMessage"));
    modes.pop_context("BContext");
    assert!(modes.allows_text("BMessage"));
}

/// The group is looked up by name at the pop: a name pushed before its group was made puts that group in the slot
/// when a pop leaves it on top.
#[test]
fn pop_context_looks_the_new_top_up_by_name_at_the_pop() {
    let (mut modes, [_]) = contexts::<1>();
    modes.push_context("LateContext");
    modes.push_context("AContext");
    context(&mut modes, "LateContext", "LateMessage");
    modes.pop_context("AContext");
    assert!(modes.allows_text("LateMessage"));
    assert!(!modes.allows_text("AMessage"));
}

/// `PushContext` (0x005205A0) pushes the name on the stack (0x005205FE) before `Activate` looks it up: the stack
/// holds it whether or not a group has it, so a later pop of it cuts there and puts back the one under it.
#[test]
fn push_context_puts_the_name_on_the_stack_before_any_lookup() {
    let (mut modes, [_]) = contexts::<1>();
    modes.push_context("AContext");
    modes.push_context("LateContext");
    context(&mut modes, "BContext", "BMessage");
    modes.push_context("BContext");
    modes.pop_context("LateContext");
    assert!(modes.allows_text("AMessage"));
    assert!(!modes.allows_text("BMessage"));
}

/// `PushContext` activates the name in slot 1 (0x0052061B), the interface's: its group replaces the one there, and
/// leaves the game mode's slot as it is.
#[test]
fn push_context_puts_the_names_group_in_the_interface_slot_in_place_of_the_last() {
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    context(&mut modes, "AContext", "AMessage");
    context(&mut modes, "BContext", "BMessage");
    modes.push_context("AContext");
    assert!(modes.allows_text("AMessage"));
    modes.push_context("BContext");
    assert!(modes.allows_text("BMessage"));
    assert!(!modes.allows_text("AMessage"));
    assert!(modes.allows_text("SaveGameMessage -1 2"));
}

/// A name no group has: `Activate`'s `FindName` misses (0x00890CCC) and the slot keeps its group.
#[test]
fn push_context_of_a_name_no_group_has_keeps_the_slot() {
    let (mut modes, [_]) = contexts::<1>();
    modes.push_context("AContext");
    modes.push_context("GhostContext");
    assert!(modes.allows_text("AMessage"));
    assert_eq!(modes.named("GhostContext"), None);
}

/// A name whose group is in the set: `Activate` refuses it (0x00890D04), so the slot keeps its group, yet the name
/// is on the stack, and popping it puts back the one under it.
#[test]
fn push_context_of_a_group_in_the_set_keeps_the_slot_but_stacks_the_name() {
    let (mut modes, [_, b, c]) = contexts::<3>();
    modes.push(b);
    modes.push_context("AContext");
    modes.push_context("BContext");
    modes.pop(b);
    assert!(modes.allows_text("AMessage"));
    assert!(!modes.allows_text("BMessage"));
    modes.push_context("CContext");
    modes.pop_context("BContext");
    assert!(modes.allows_text("AMessage"));
    assert!(!modes.allows_text("CMessage"));
    assert!(!modes.is_pushed(c));
}
