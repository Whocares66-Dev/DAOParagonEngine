//! Template and instance fields, allegiance, and event listeners.

use crate::world::World;
use crate::world::state::object::ObjectType;

/// The script of `c`'s events, as its template names it.
pub(super) fn with_script(w: &mut World, c: u32, script: &str) {
    w.script_state_mut(c).expect("the object").script = script.into();
}

/// `o`'s group as perception reads it.
pub(super) fn group_of(w: &World, o: u32) -> i32 {
    crate::game::combat::perception::group(w, o)
}

/// `o` of `group` (its GroupId).
pub(super) fn in_group(w: &mut World, o: u32, group: i32) {
    w.standing_mut(o).expect("the object").allegiance.group = group;
}

/// Whether `a` is hostile to `b`, and to the group `group`.
pub(super) fn hostile(w: &World, a: u32, b: u32) -> bool {
    crate::game::combat::hostile_to(w, a, b)
}

pub(super) fn hostile_to_group(w: &World, group: i32, o: u32) -> bool {
    crate::game::combat::hostile_to_group(w, group, o)
}

/// An instance's own values in an `.are` as the engine reads them over its template's: the state they give.
pub(super) fn instance_values(
    values: &crate::world::area::InstanceValues,
    kind: ObjectType,
) -> Vec<(&'static str, i32)> {
    crate::world::area::instance_state(values, kind)
}

/// Of an instance's object block (`CCObject::ReadFields` 0x0069AAD0), the fields it has.
pub(super) fn instance() -> crate::world::area::InstanceReactions {
    crate::world::area::InstanceReactions::default()
}

/// `o` read from its area instance's object block (`CCObject::ReadFields` 0x0069AAD0) over what it holds.
pub(super) fn read_instance(w: &mut World, o: u32, block: &crate::world::area::InstanceReactions) {
    w.read_instance_reactions(o, block);
}

/// `o` as its template's load leaves it: its script, plot flag, group, a switched-off event and its dialog.
pub(super) fn from_template(w: &mut World, o: u32, script: &str, group: i32, off: i32, dialog: &str) {
    let state = w.script_state_mut(o).expect("the object");
    state.script = script.into();
    state.disabled_events.insert(off);
    let standing = w.standing_mut(o).expect("the object");
    standing.protection.plot = true;
    standing.allegiance.group = group;
    w.get_mut(o).expect("the object").dialog.conversation = dialog.into();
}

/// An object's state value under `key` (its records', else its activity's), as the script command that reads it
/// answers.
pub(super) fn state_of(w: &World, o: u32, key: &str) -> Option<i32> {
    assert!(w.get(o).is_some(), "the object");
    let activity = || w.activity(o).and_then(|a| a.field(key));
    w.object_field(o, key).or_else(activity).and_then(|v| v.word())
}

/// An object's event script.
pub(super) fn script_of(w: &World, o: u32) -> String {
    w.script_state(o).expect("the object").script.clone()
}

/// The ids listening to `o`'s events of `kind`, in their order.
pub(super) fn listeners(w: &World, o: u32, kind: i32) -> Vec<u32> {
    w.listeners_of(o, kind).to_vec()
}

/// `o`'s events of `kind` switched off or on behind any script's back, as its template or a save leaves them.
pub(super) fn switch_event(w: &mut World, o: u32, kind: i32, off: bool) {
    let events = &mut w.script_state_mut(o).expect("the object").disabled_events;
    if off {
        events.insert(kind);
    } else {
        events.remove(&kind);
    }
}

/// The event types `o` has switched off, in ascending order.
pub(super) fn events_switched_off(w: &World, o: u32) -> Vec<i32> {
    let mut off: Vec<i32> = w
        .script_state(o)
        .expect("the object")
        .disabled_events
        .iter()
        .copied()
        .collect();
    off.sort_unstable();
    off
}

/// `o`'s dialog (its conversation's name), if it has one.
pub(super) fn dialog_of(w: &World, o: u32) -> String {
    w.get(o).expect("the object").dialog.conversation.clone()
}

/// Whether `o` may be destroyed (its destroyable byte).
pub(super) fn destroyable(w: &World, o: u32) -> bool {
    assert!(w.get(o).is_some(), "the object");
    w.destroyable(o)
}

/// `o`'s AI level held at `level`, locked or not, as its template or an earlier read left it.
pub(super) fn ai_level_held(w: &mut World, o: u32, level: i32, locked: bool) {
    let held = &mut w.activity_mut(o).expect("the object").ai_level;
    held.level = level;
    if locked {
        held.lock = true;
    }
}

/// Whether `o` has events of `kind` switched off.
pub(super) fn switched_off(w: &World, o: u32, kind: i32) -> bool {
    w.script_state(o).expect("the object").disabled_events.contains(&kind)
}

/// `o`'s AI level, and whether it is locked.
pub(super) fn ai_level(w: &World, o: u32) -> (i32, bool) {
    (
        crate::ai::ai_level::ai_level(w, o),
        w.activity(o).expect("the object").ai_level.lock,
    )
}

// The places' set-ups and readers, moved with the command chain's places requirements.
