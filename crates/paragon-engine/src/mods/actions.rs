//! Executes buffered [`ModActions`] against the live Paragon rules world with full script &
//! table context.

use bevy::prelude::*;
use paragon_core::game::commands::{self, CommandData, Location};
use paragon_core::game::effects::remove_effects_where;
use paragon_core::game::party::selection;
use paragon_core::gui::FloatyRequest;
use paragon_core::gui::tutorials::user_set_paused;
use paragon_core::scripting::event_types::command_complete;
use paragon_core::scripting::events::EventData;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::creature::setters::set_animation_paused;
use paragon_plugin::actions::{ModAction, ModActions};

use crate::scripting::rules;

/// Flushes all pending [`ModAction`]s queued during [`paragon_plugin::ModStage::PreWorldTick`].
pub(super) fn flush_pre_tick_mod_actions(world: &mut World) {
    flush_mod_actions(world);
}

/// Flushes all pending [`ModAction`]s queued during [`paragon_plugin::ModStage::PostWorldTick`].
pub(super) fn flush_post_tick_mod_actions(world: &mut World) {
    flush_mod_actions(world);
}

/// Flushes all pending [`ModAction`]s queued by mods during the preceding stage.
fn flush_mod_actions(world: &mut World) {
    let actions: Vec<ModAction> = {
        let Some(mut queue) = world.get_resource_mut::<ModActions>() else {
            return;
        };
        if queue.is_empty() {
            return;
        }
        queue.drain()
    };
    if !world.contains_resource::<paragon_core::world::ActiveModule>() {
        return;
    }

    let handled = rules::with_scripts(world, |rules, install, cache, talks| {
        crate::scripting::with_world_functions(rules, install, cache, talks, |f| {
            for action in &actions {
                apply_action_with_scripts(f, action);
            }
        });
    });

    if handled.is_none() {
        let rules = RulesWorld::from_ecs_mut(world);
        for action in &actions {
            apply_action_world_only(rules, action);
        }
    }
}

fn apply_action_with_scripts(f: &mut paragon_core::scripting::commands::Functions<'_>, action: &ModAction) {
    match action {
        ModAction::ClearCommands { creature, hard } => {
            let tables = f.game.tables;
            f.game.world.clear_all_commands_with(tables, *creature, *hard, false);
        }
        ModAction::SelectControlled { creature } => {
            selection::select(&mut f.game, *creature, false);
        }
        ModAction::PokeAi { creature } => {
            let ev = command_complete::successful_wait(*creature);
            f.game.world.deliver_now(*creature, ev, None);
        }
        ModAction::QueueAttack { attacker, target } => {
            let cmd = CommandData {
                kind: commands::ATTACK,
                objects: vec![*target],
                ..CommandData::default()
            };
            commands::queue::queue_new_command(&mut f.game, *attacker, cmd, -1, true);
        }
        ModAction::QueueUseAbility {
            caster,
            ability,
            target,
            position,
            conjure_secs,
        } => {
            let loc = position.map(|pos| Location {
                area: f.game.world.place(*caster).map_or(0, |p| p.area),
                position: pos,
                facing: 0.0,
                orientation: None,
            });
            let cmd = CommandData {
                kind: commands::USE_ABILITY,
                ints: vec![*ability],
                floats: vec![*conjure_secs],
                objects: vec![target.unwrap_or(OBJECT_INVALID)],
                location: loc,
                ..CommandData::default()
            };
            commands::queue::queue_new_command(&mut f.game, *caster, cmd, -1, true);
        }
        ModAction::QueueMoveToObject {
            creature,
            target,
            within_meters,
        } => {
            let cmd = CommandData {
                kind: commands::MOVE_TO_OBJECT,
                objects: vec![*target],
                floats: vec![*within_meters],
                flags: vec![false, true],
                ..CommandData::default()
            };
            commands::queue::queue_new_command(&mut f.game, *creature, cmd, -1, true);
        }
        ModAction::DisplayFloaty { target, text, color } => {
            f.game.world.interface_mut().floaties.push(FloatyRequest::Message {
                object: *target,
                text: text.clone(),
                style: 0,
                colour: *color,
                duration: 2.0,
            });
        }
        ModAction::SignalModuleEvent {
            event_id,
            object,
            int0,
            int1,
        } => {
            let module = f.game.world.module();
            let mut ev = EventData::new(*event_id);
            ev.creator = object.unwrap_or(module);
            ev.data.set_ints(vec![*int0, *int1]);
            if let Some(o) = object {
                ev.data.set_objects(vec![*o]);
            }
            f.game.world.deliver_now(module, ev, None);
        }
        ModAction::SetCooldown {
            creature,
            ability,
            item_tag,
            remaining_secs,
            total_secs,
        } => {
            if let Some(ab) = f.game.world.abilities_mut(*creature) {
                ab.cooldowns_mut()
                    .set_exact(*ability, item_tag, *remaining_secs, *total_secs);
            }
        }
        ModAction::RemoveEffectType { creature, effect_type } => {
            let kind = *effect_type;
            remove_effects_where(&mut f.game, *creature, |e| e.kind == kind);
        }
        ModAction::SetAnimationFrozen { creature, frozen } => {
            set_animation_paused(f.game.world, *creature, *frozen);
        }
        ModAction::SetPaused { paused, by_player } => {
            if *by_player {
                user_set_paused(&mut f.game, *paused);
            } else {
                f.game.world.set_paused(*paused);
            }
        }
        ModAction::FaceTarget { creature, target } => {
            face_target_creature(f.game.world, *creature, *target);
        }
        ModAction::SpawnVfx {
            target,
            vfx_row,
            duration_secs,
            location,
            tag,
        } => {
            paragon_core::game::effects::engine_adds::spawn_mod_visual_effect(
                &mut f.game,
                *target,
                *vfx_row,
                *duration_secs,
                *location,
                *tag,
            );
        }
        ModAction::RemoveVfx { target, vfx_row, tag } => {
            paragon_core::game::effects::engine_adds::remove_mod_visual_effect(&mut f.game, *target, *vfx_row, *tag);
        }
        ModAction::PlayCreatureAnimation {
            creature,
            animation_id,
            interruptible,
        } => {
            let mut flags = vec![false; commands::queue::PLAY_INTERRUPTIBLE_FLAG + 1];
            flags[commands::queue::PLAY_INTERRUPTIBLE_FLAG] = *interruptible;
            let cmd = CommandData {
                kind: commands::PLAY_ANIMATION,
                ints: vec![*animation_id, 0, 0, 1],
                flags,
                ..CommandData::default()
            };
            commands::queue::queue_new_command(&mut f.game, *creature, cmd, -1, true);
        }
    }
}

fn apply_action_world_only(world: &mut RulesWorld, action: &ModAction) {
    match action {
        ModAction::DisplayFloaty { target, text, color } => {
            world.interface_mut().floaties.push(FloatyRequest::Message {
                object: *target,
                text: text.clone(),
                style: 0,
                colour: *color,
                duration: 2.0,
            });
        }
        ModAction::SetCooldown {
            creature,
            ability,
            item_tag,
            remaining_secs,
            total_secs,
        } => {
            if let Some(ab) = world.abilities_mut(*creature) {
                ab.cooldowns_mut()
                    .set_exact(*ability, item_tag, *remaining_secs, *total_secs);
            }
        }
        ModAction::SetAnimationFrozen { creature, frozen } => {
            set_animation_paused(world, *creature, *frozen);
        }
        ModAction::SetPaused { paused, .. } => {
            world.set_paused(*paused);
        }
        ModAction::FaceTarget { creature, target } => {
            face_target_creature(world, *creature, *target);
        }
        ModAction::ClearCommands { .. }
        | ModAction::SelectControlled { .. }
        | ModAction::PokeAi { .. }
        | ModAction::QueueAttack { .. }
        | ModAction::QueueUseAbility { .. }
        | ModAction::QueueMoveToObject { .. }
        | ModAction::SignalModuleEvent { .. }
        | ModAction::RemoveEffectType { .. }
        | ModAction::SpawnVfx { .. }
        | ModAction::RemoveVfx { .. }
        | ModAction::PlayCreatureAnimation { .. } => {}
    }
}

fn face_target_creature(world: &mut RulesWorld, creature: u32, target: u32) {
    let Some(target_pos) = world.place(target).map(|p| p.position) else {
        return;
    };
    if let Some(place) = world.place_mut(creature) {
        let dx = target_pos.x - place.position.x;
        let dy = target_pos.y - place.position.y;
        if dx * dx + dy * dy > 1e-4 {
            place.set_facing((-dx).atan2(dy).to_degrees());
        }
    }
}

#[cfg(test)]
#[test]
fn plugin_poke_exposes_the_command_owner() {
    use crate::scripting::ScriptCache;
    use crate::world::level::Install;
    use paragon_core::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_OBJECT, SET_LOCAL_OBJECT};
    use paragon_core::scripting::machine::{Op, Script};
    use paragon_core::scripting::value::Value;
    use paragon_core::world::state::object::ObjectType;
    use std::sync::Arc;

    let mut w = RulesWorld::default();
    let id = w.add(ObjectType::Creature, "npc", "npc", w.module(), Default::default());
    let state = w.script_state_mut(id).unwrap();
    state.script = "report".into();
    state.locals.objects.declare("owner".into(), 0);
    let cache = ScriptCache::holding(Script::assemble(
        "report",
        vec![
            Op::Const(Value::Int(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            },
            Op::Const(Value::String("owner".into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
            Op::Retn,
        ],
    ));
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
    let install = paragon_assets::Index::build(&empty, None, None).unwrap();
    let ecs = w.ecs_mut();
    ecs.insert_resource(Install(Arc::new(install)));
    ecs.insert_resource(cache);
    crate::scripting::refresh_script_host_now(ecs);
    let mut actions = ModActions::default();
    actions.poke_ai(id);
    ecs.insert_resource(actions);
    flush_pre_tick_mod_actions(ecs);
    assert_eq!(w.script_state(id).unwrap().locals.objects.get("owner"), Some(&id));
}
