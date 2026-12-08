//! Cycling the explore mode's target with the keyboard: the three candidate rules (a creature, a hostile, a usable
//! object) and the sorted step through the candidates, as `GameModeExplore` does it for
//! `SelectNext/PreviousCreatureTargetMessage`, `...HostileTargetMessage` and `...UsableObjectMessage`
//! (handlers 0x0070EE10 .. 0x0070F580).
//!
//! Each handler builds an `AreaObjectsIterator` over the controlled creature's area (0x007C5430 collects its objects
//! the rule accepts), then `TargetIterator::StepSortedTarget` (0x007C52C0) sorts them by screen x
//! (`World::ObjectScreenX` 0x007C4EB0, through `AreaObjectsIterator::LessByScreenX` 0x007C4F50), finds the current
//! target in the sort and moves by one, clamped to the ends: no wrap. The host answers what only it knows (the
//! projection, the primary action kind 0x0070CAD0, the object's selectable flags) in [`Candidate`].

mod candidates;
mod messages;
mod selection;

pub use candidates::{AreaObjectsIterator, Candidate, TARGET_RADIUS, TargetRule, step_sorted_target};
pub use messages::{
    handle_message_activate_analog_target_mode_message, handle_message_activate_linear_target_mode_message,
    handle_message_select_next_creature_target_message, handle_message_select_next_hostile_target_message,
    handle_message_select_next_usable_object_message, handle_message_select_previous_creature_target_message,
    handle_message_select_previous_hostile_target_message, handle_message_select_previous_usable_object_message,
};
pub use selection::{get_targeting_start_object_id, select_target};

#[cfg(test)]
mod tests;
