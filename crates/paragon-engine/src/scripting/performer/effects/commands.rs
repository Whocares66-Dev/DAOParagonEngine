//! Starting and completing ExecuteEffect commands.

use crate::scripting::ScriptTrace;
use bevy::prelude::*;
use paragon_core::game::commands::{EXECUTE_EFFECT, queue::Orders};
use paragon_core::world::state::death_effect::PendingDeath;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::timer::WorldClock;

pub(super) fn effect_command_queued(orders: &Orders) -> bool {
    orders.current.is_none()
        && orders
            .commands
            .front()
            .is_some_and(|command| command.kind == EXECUTE_EFFECT)
}

/// Begin the queued ExecuteEffect at the creature's turn. Its start adds only sub-action 51 and restarts the
/// pending death timer; it runs no scripts.
pub(in crate::scripting) fn begin_effect_command(
    pass: Res<crate::scripting::world_pass::PassCreature>,
    clock: Res<WorldClock>,
    table: Res<Objects>,
    mut objects: Query<(&Object, &mut Orders, Option<&mut PendingDeath>)>,
    mut trace: Option<ResMut<ScriptTrace>>,
    mut commands: Commands,
) {
    use paragon_core::game::carry_out::{Entry, SubAction, SubActionList};
    let id = pass.id;
    let Some(entity) = table.entity(id) else { return };
    let Ok((object, mut orders, pending)) = objects.get_mut(entity) else {
        return;
    };
    if !effect_command_queued(&orders) {
        return;
    }
    orders.current = orders.commands.pop_front();
    if object.kind == ObjectType::Creature {
        orders.sub_actions = SubActionList::of(vec![Entry::new(
            SubAction::ExecuteEffect {
                kept: None,
                loaded: false,
            },
            false,
        )]);
        if let Some(mut dying) = pending
            && dying.due.is_none()
        {
            // The core start's fallback until the host supplies the death clip's length.
            dying.due = Some(clock.now + 2.0);
            commands.trigger(paragon_core::game::effects::death::DeathRestart { entity });
        }
    } else {
        orders.sub_actions = SubActionList::default();
    }
    if let Some(trace) = trace.as_mut() {
        let now = clock.now as f32;
        trace.push_with(|| format!("{now:.2} s: object {id} begins command 32"));
    }
}
