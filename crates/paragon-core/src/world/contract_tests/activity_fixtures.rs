//! Object activation, effects, and commands.

use super::functions;
use crate::game::effects::visuals::VisualOrder;
use crate::scripting::machine::Script;
use crate::scripting::value::Value;
use crate::world::World;
use std::sync::Arc;

/// A conversation's participant frozen by the dialogue, or let go.
pub(in crate::world) fn talking(w: &mut World, id: u32, on: bool) {
    if on {
        w.insert_frozen(id);
    } else {
        w.remove_frozen(id);
    }
}

/// `c`'s modal list (the stats' modes in force), as a save's load leaves it.
pub(super) fn in_modes(w: &mut World, c: u32, modes: &[i32]) {
    w.creature_data_mut(c).modal = modes.to_vec();
}

/// A use of `ability` queued at the back of `c`'s list, as `CCObject::QueueCommand` (0x0073CD10) queues it.
pub(super) fn queue_use_ability(w: &mut World, c: u32, ability: i32) -> bool {
    let order = crate::game::commands::CommandData {
        kind: crate::game::commands::USE_ABILITY,
        ints: vec![ability],
        ..Default::default()
    };
    w.add_command(c, order)
}

/// Whether the creature `o`'s effects were applied again or taken off since the last look, the mark cleared: the
/// holder's slot 0x34 (`CCCreature::MarkEffectsDirty` 0x0069EB30), which `ApplyAllEffects` (0x007A17D0) runs once
/// whatever the holder lists (0x007A16C5).
pub(super) fn effects_marked(w: &mut World, o: u32) -> bool {
    w.creature_mut(o)
        .is_some_and(|c| std::mem::replace(&mut c.timers.effects_dirty, false))
}

/// The changes of activity the host's pictures were told since the last look, taken from the pictures' stream: (object,
/// active).
pub(super) fn activity_told(w: &mut World) -> Vec<(u32, bool)> {
    w.visuals_mut()
        .take(|o| matches!(o, VisualOrder::Activity(_)))
        .into_iter()
        .filter_map(|o| match o {
            VisualOrder::Activity(a) => Some((a.object, a.active)),
            _ => None,
        })
        .collect()
}

/// The objects whose visual effects the host was asked to stop since the last look, taken: (object, gracefully).
pub(super) fn visuals_stopped(w: &mut World) -> Vec<(u32, bool)> {
    w.visuals_mut()
        .take(|o| matches!(o, VisualOrder::Removal(_)))
        .into_iter()
        .filter_map(|o| match o {
            VisualOrder::Removal(r) => Some((r.object, r.gracefully)),
            _ => None,
        })
        .collect()
}

/// The clips the host was handed to play for an activation, since the last look, taken: (object, animation).
pub(super) fn activation_clips(w: &mut World) -> Vec<(u32, i32)> {
    w.take_told::<crate::animation::play::Played>()
        .into_iter()
        .map(|c| (c.object, c.row))
        .collect()
}

/// Whether `o` is active, its deactivation pending, and interactive (+0x420, +0x421, the interactive byte).
pub(super) fn activity(w: &World, o: u32) -> (bool, bool, bool) {
    let a = w.activity(o).expect("the object");
    (
        a.active,
        a.deactivating,
        w.standing(o).expect("the object").interaction.interactive,
    )
}

/// `o`'s commands, front first, as (kind, static).
pub(super) fn commands(w: &World, o: u32) -> Vec<(i32, bool)> {
    let x = w.orders(o).expect("the object");
    x.commands.iter().map(|c| (c.kind, c.is_static)).collect()
}

/// The front command of `o`'s queue, whole.
pub(super) fn front_command(w: &World, o: u32) -> crate::game::commands::CommandData {
    w.orders(o)
        .expect("the object")
        .commands
        .front()
        .cloned()
        .expect("a command")
}

/// A command of `kind` queued at the back of `o`'s list, static or not, as a script's AddCommand queues it.
pub(super) fn queued_command(w: &mut World, o: u32, kind: i32, is_static: bool) {
    let command = crate::game::commands::CommandData {
        kind,
        floats: vec![1.0],
        is_static,
        ..Default::default()
    };
    w.orders_mut(o).expect("the object").commands.push_back(command);
}

/// `o`'s effects, as (type, creator, duration type, its script ints, duration ms, elapsed ms), the invalidated left
/// out.
pub(super) fn effects_of(w: &World, o: u32) -> Vec<(i32, u32, i32, Vec<i32>, i32, i32)> {
    w.effects(o)
        .expect("the object")
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| {
            (
                e.kind,
                e.creator,
                e.duration_type,
                e.script.ints().to_vec(),
                e.duration_ms,
                e.elapsed_ms,
            )
        })
        .collect()
}

/// `o`'s effect ids, the invalidated left out.
pub(super) fn effect_ids(w: &World, o: u32) -> Vec<i32> {
    w.effects(o)
        .expect("the object")
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect()
}

/// An effect `o` holds as an apply leaves it.
pub(super) fn holding_effect(w: &mut World, o: u32, effect: crate::game::effects::EffectData) {
    w.effects_mut(o).expect("the object").push(effect);
}

/// A temporary grab of `ability` with an animation and a priority, effect `id` (`TYPE_GRABBED`): sync where the ability
/// has a row in the sync table.
pub(super) fn grab(id: i32, ability: i32) -> crate::game::effects::EffectData {
    crate::game::effects::EffectData {
        id,
        kind: crate::game::sync::TYPE_GRABBED,
        duration_type: crate::game::effects::DURATION_TEMPORARY,
        ability,
        animation: 148,
        priority: 981,
        ..Default::default()
    }
}

/// The clips' lengths an activation's tests read: appearance any, row 648 4.1667 s (c_ragedemon.appr.ani), row 1 3.3 s.
pub(super) fn activation_clip_lengths() -> crate::test_support::Clips {
    crate::test_support::Clips::default()
        .length(crate::test_support::ANY, 648, 4.1667)
        .length(crate::test_support::ANY, 1, 3.3)
}

/// A script's SetObjectActive(o, active, animation, vfx), with [`activation_clip_lengths`] at hand, over an int 9 the
/// test left beneath: what the stack holds after.
pub(super) fn set_object_active(w: &mut World, o: u32, active: bool, animation: i32, vfx: i32) -> Vec<Value> {
    use crate::scripting::machine::{Machine, Op};
    #[rustfmt::skip]
    let ops = vec![
        Op::Const(Value::Int(9)),
        Op::Const(Value::Int(vfx)),
        Op::Const(Value::Int(animation)),
        Op::Const(Value::Int(active.into())),
        Op::Const(Value::Object(o)),
        Op::Action { command: crate::scripting::commands::names::SET_OBJECT_ACTIVE, args: 4 },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let data = activation_clip_lengths();
    let mut f = functions(w);
    f.game.tables = &data;
    let mut machine = Machine::default();
    machine.run(&script, &mut f).expect("SetObjectActive runs");
    machine.stack().to_vec()
}

/// The object's own `SetActive(o, on)` (`CCObject::SetActive` 0x00698CD0) as the engine calls it, with `rows` as the
/// effects' tables where given.
pub(super) fn engine_set_active(w: &mut World, o: u32, on: bool, rows: Option<&crate::test_support::Tables>) {
    match rows {
        Some(rows) => {
            let mut f = functions(w);
            f.game.tables = rows;
            crate::world::objects::script_commands::set_active(&mut f.game, o, on);
        }
        None => w.set_active(o, on),
    }
}

/// `o` with a deactivation pending (+0x421), as an animated SetObjectActive leaves it.
pub(super) fn deactivation_pending(w: &mut World, o: u32) {
    w.activity_mut(o).expect("the object").deactivating = true;
}

/// Each pending death and the command currently running on its holder.
pub(super) fn deaths_under_way(w: &World) -> Vec<(u32, u32, Option<i32>)> {
    w.deaths()
        .dying
        .iter()
        .map(|d| {
            let current = w.orders(d.creature).unwrap().current.as_ref().map(|c| c.kind);
            (d.creature, d.killer, current)
        })
        .collect()
}

/// A pending death whose static ExecuteEffect command is already running.
pub(super) fn dying(w: &mut World, creature: u32, killer: u32) {
    use crate::game::commands::EXECUTE_EFFECT;
    w.set_pending_death(creature, killer);
    queued_command(w, creature, EXECUTE_EFFECT, true);
    let started = w.start_next(creature, &crate::game::NoTables).unwrap();
    assert_eq!((started.kind, started.is_static), (EXECUTE_EFFECT, true));
}

/// `c` made an active member of the party (SetFollowerState(ACTIVE)).
pub(in crate::world) fn joins_party(w: &mut World, c: u32) {
    crate::game::party::membership::set_follower_state(w, c, crate::game::party::membership::ACTIVE);
}

/// `id` active or not, set behind its area's back (no script command, no event).
pub(super) fn active_byte(w: &mut World, id: u32, active: bool) {
    w.activity_mut(id).expect("the object").active = active;
}
