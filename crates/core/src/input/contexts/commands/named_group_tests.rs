use crate::input::modes::{GroupId, InputModes};
use crate::input::tables::NumberedInput;

fn context(modes: &mut InputModes, name: &str, text: &str) -> GroupId {
    let group = modes.create(name);
    modes.allow_text(group, text);
    group
}

fn contexts<const N: usize>() -> (InputModes, [GroupId; N]) {
    let mut modes = InputModes::default();
    let groups = std::array::from_fn(|i| {
        let letter = char::from(b'A' + i as u8);
        context(&mut modes, &format!("{letter}Context"), &format!("{letter}Message"))
    });
    (modes, groups)
}

/// A name no group has is not found by `FindName` (0x0088ECA0), and the pop skips the rest (0x0088F8DF): the
/// movies' `DeactivateContext` of such a name changes nothing and makes no group.
#[test]
fn pop_of_a_name_no_group_has_changes_nothing() {
    use crate::input::contexts::{ContextCommand, apply};
    let (mut modes, [a]) = contexts::<1>();
    modes.push(a);
    apply(&mut modes, ContextCommand::Deactivate("GhostContext".to_owned()));
    assert_eq!(modes.named("GhostContext"), None);
    assert!(modes.is_pushed(a));
    assert!(modes.allows_text("AMessage"));
    // The name has to be equal whole: a prefix of a group's name is another name.
    apply(&mut modes, ContextCommand::Deactivate("AContex".to_owned()));
    assert!(modes.is_pushed(a));
    apply(&mut modes, ContextCommand::Deactivate("AContext".to_owned()));
    assert!(!modes.is_pushed(a));
}

/// `Push` (0x00890D40) finds the name first (`FindName` 0x0088ECA0). If no group has it, the end node fails the
/// compare at 0x00890D6C and the push returns: no group is made and none is turned on.
#[test]
fn push_of_a_name_no_group_has_changes_nothing() {
    use crate::input::contexts::{ContextCommand, apply};
    let mut modes = InputModes::default();
    apply(&mut modes, ContextCommand::Activate("GhostContext".into()));
    assert_eq!(modes.named("GhostContext"), None);
    assert!(!modes.allows_text("SaveGameMessage -1 2"));
    assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
}

/// Through `ActivateContext`, a name a group has is pushed: the movie's group made by `CreateContext` goes on.
#[test]
fn push_by_a_movies_name_turns_its_group_on() {
    use crate::input::contexts::{ContextCommand, apply};
    let (mut modes, [a]) = contexts::<1>();
    apply(&mut modes, ContextCommand::Activate("AContext".into()));
    assert!(modes.is_pushed(a));
    assert!(modes.allows_text("AMessage"));
}
