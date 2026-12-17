//! Starting ExecuteEffect commands.

use crate::scripting::{ScriptTrace, rules};
use bevy::prelude::*;

/// Part of `CCObject::StepCommands` (0x0073D320): the ExecuteEffect first in the queue of the creature whose turn it is
/// begun where its step passed it by (a creature in an effect's pose, or with no body), by core's start
/// ([`begin_execute_effect`](paragon_core::game::effects::animation::begin_execute_effect): `StartNextCommand`
/// 0x0073C7D0, for an active object only).
pub(in crate::scripting) fn begin_effect_command(world: &mut World) {
    let Some(id) = world
        .get_resource::<crate::scripting::world_pass::PassCreature>()
        .map(|p| p.id)
    else {
        return;
    };
    if !rules::has_rules(world) {
        return;
    }
    let rules = rules::rules_mut(world);
    if !paragon_core::game::effects::animation::begin_execute_effect(rules, id) {
        return;
    }
    let now = rules.clock().now as f32;
    if let Some(mut trace) = world.get_resource_mut::<ScriptTrace>() {
        trace.push_with(|| format!("{now:.2} s: object {id} begins command 32"));
    }
}
