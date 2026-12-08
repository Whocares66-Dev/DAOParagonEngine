use super::{Candidate, TargetRule, get_targeting_start_object_id, select_target, step_sorted_target};
use crate::world::World;
use crate::world::state::object::Object;

/// `GameModeExplore::HandleMessage_ActivateLinearTargetModeMessage` (0x0070D650): the analog handler's selection
/// ([`handle_message_activate_analog_target_mode_message`], the same calls at 0x0070D661 and 0x0070D669); the message
/// is always taken (`MOV AL, 1`, 0x0070D66E). Not kept: its zeroing of the pad stick's +0xB4 and +0xB8 first
/// (0x0070D655), which no analog targeting here reads.
pub fn handle_message_activate_linear_target_mode_message(
    world: &World,
    pending: Option<u32>,
    selected: &mut Option<u32>,
    can_glow: impl FnOnce(u32, &Object) -> bool,
    name: impl FnOnce(&Object) -> String,
) -> Option<Option<String>> {
    handle_message_activate_analog_target_mode_message(world, pending, selected, can_glow, name)
}

/// `GameModeExplore::HandleMessage_ActivateAnalogTargetModeMessage` (0x0070D680): [`select_target`] of
/// [`get_targeting_start_object_id`] (0x0070D683, 0x0070D68B), its answer [`select_target`]'s; the message is always
/// taken (`MOV AL, 1`, 0x0070D690).
pub fn handle_message_activate_analog_target_mode_message(
    world: &World,
    pending: Option<u32>,
    selected: &mut Option<u32>,
    can_glow: impl FnOnce(u32, &Object) -> bool,
    name: impl FnOnce(&Object) -> String,
) -> Option<Option<String>> {
    let start = get_targeting_start_object_id(world, pending, *selected, can_glow);
    select_target(world, selected, start, name)
}

/// `GameModeExplore::HandleMessage_SelectNextCreatureTargetMessage` (0x0070EE10): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsCreatureTargetCandidate` (0x0070BFA0, [`TargetRule::Creature`])
/// as its rule (0x0070EE45), stepped one on (`StepSortedTarget(1)`, 0x0070EE58: [`step_sorted_target`] over the
/// `candidates` the host collected of the controlled creature's area), and [`select_target`] of the id it gives, -1
/// included (0x0070EE60); its answer [`select_target`]'s. The message is always taken (`MOV AL, 1`, 0x0070EE76).
pub fn handle_message_select_next_creature_target_message(
    world: &World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&Object) -> String,
) -> Option<Option<String>> {
    let next = step_sorted_target(candidates, TargetRule::Creature, *selected, 1);
    select_target(world, selected, next, name)
}

/// `GameModeExplore::HandleMessage_SelectPreviousCreatureTargetMessage` (0x0070EE90): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsCreatureTargetCandidate` (0x0070BFA0, [`TargetRule::Creature`])
/// as its rule (0x0070EEC5), stepped one back (`StepSortedTarget(-1)`, 0x0070EED8: [`step_sorted_target`] over the
/// `candidates` the host collected of the controlled creature's area), and [`select_target`] of the id it gives, -1
/// included (0x0070EEE0); its answer [`select_target`]'s. The message is always taken (`MOV AL, 1`, 0x0070EEF6).
pub fn handle_message_select_previous_creature_target_message(
    world: &World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&Object) -> String,
) -> Option<Option<String>> {
    let previous = step_sorted_target(candidates, TargetRule::Creature, *selected, -1);
    select_target(world, selected, previous, name)
}

/// `GameModeExplore::HandleMessage_SelectNextHostileTargetMessage` (0x0070F400): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsHostileTargetCandidate` (0x0070EF20, [`TargetRule::Hostile`]:
/// any object with a primary action, whatever its type) as its rule (0x0070F435), stepped one on
/// (`StepSortedTarget(1)`, 0x0070F448: [`step_sorted_target`] over the `candidates` the host collected of the
/// controlled creature's area), and [`select_target`] of the id it gives, -1 included (0x0070F450); its answer
/// [`select_target`]'s. The message is always taken (`MOV AL, 1`, 0x0070F466).
pub fn handle_message_select_next_hostile_target_message(
    world: &World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&Object) -> String,
) -> Option<Option<String>> {
    let next = step_sorted_target(candidates, TargetRule::Hostile, *selected, 1);
    select_target(world, selected, next, name)
}

/// `GameModeExplore::HandleMessage_SelectPreviousHostileTargetMessage` (0x0070F480): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsHostileTargetCandidate` (0x0070EF20, [`TargetRule::Hostile`]:
/// any object with a primary action, whatever its type) as its rule (0x0070F4B5), stepped one back
/// (`StepSortedTarget(-1)`, 0x0070F4C8: [`step_sorted_target`] over the `candidates` the host collected of the
/// controlled creature's area), and [`select_target`] of the id it gives, -1 included (0x0070F4D0); its answer
/// [`select_target`]'s. The message is always taken (`MOV AL, 1`, 0x0070F4E6).
pub fn handle_message_select_previous_hostile_target_message(
    world: &World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&Object) -> String,
) -> Option<Option<String>> {
    let previous = step_sorted_target(candidates, TargetRule::Hostile, *selected, -1);
    select_target(world, selected, previous, name)
}

/// `GameModeExplore::HandleMessage_SelectNextUsableObjectMessage` (0x0070F500): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsUsableObjectCandidate` (0x0070EFA0, [`TargetRule::Usable`]: an
/// object with a primary action that is not a creature) as its rule (0x0070F535), stepped one on
/// (`StepSortedTarget(1)`, 0x0070F548: [`step_sorted_target`] over the `candidates` the host collected of the
/// controlled creature's area), and [`select_target`] of the id it gives, -1 included (0x0070F550); its answer
/// [`select_target`]'s. The message is always taken (`MOV AL, 1`, 0x0070F566).
pub fn handle_message_select_next_usable_object_message(
    world: &World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&Object) -> String,
) -> Option<Option<String>> {
    let next = step_sorted_target(candidates, TargetRule::Usable, *selected, 1);
    select_target(world, selected, next, name)
}

/// `GameModeExplore::HandleMessage_SelectPreviousUsableObjectMessage` (0x0070F580): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsUsableObjectCandidate` (0x0070EFA0, [`TargetRule::Usable`]: an
/// object with a primary action that is not a creature) as its rule (0x0070F5B5), stepped one back
/// (`StepSortedTarget(-1)`, 0x0070F5C8: [`step_sorted_target`] over the `candidates` the host collected of the
/// controlled creature's area), and [`select_target`] of the id it gives, -1 included (0x0070F5D0); its answer
/// [`select_target`]'s. The message is always taken (`MOV AL, 1`, 0x0070F5E6).
pub fn handle_message_select_previous_usable_object_message(
    world: &World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&Object) -> String,
) -> Option<Option<String>> {
    let previous = step_sorted_target(candidates, TargetRule::Usable, *selected, -1);
    select_target(world, selected, previous, name)
}
