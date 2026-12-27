//! Executes buffered [`ModActions`] against the live Paragon rules world with full script &
//! table context.

use bevy::prelude::*;
use paragon_core::game::abilities::giving::{Acquisition, add_ability, remove_creature_ability};
use paragon_core::game::commands::{self, CommandData, Location};
use paragon_core::game::effects::remove_effects_where;
use paragon_core::game::items::inventory;
use paragon_core::game::party::selection;
use paragon_core::gui::FloatyRequest;
use paragon_core::gui::tutorials::user_set_paused;
use paragon_core::scripting::event_types::command_complete;
use paragon_core::scripting::events::{self, EventData};
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::creature::setters::set_animation_paused;
use paragon_core::world::destroy;
use paragon_core::world::objects::create;
use paragon_core::world::plots::flags;
use paragon_core::world::state::object::ObjectType;
use paragon_plugin::actions::{LocalVarValue, ModAction, ModActions};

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
            let cmd = CommandData {
                kind: commands::USE_ABILITY,
                ints: vec![*ability],
                floats: vec![*conjure_secs],
                objects: vec![target.unwrap_or(OBJECT_INVALID)],
                // Vector 0 the point (`COMMANDUSEABILITY` 0x006701B0).
                vectors: position.iter().copied().collect(),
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
        ModAction::DisplayFloaty { .. }
        | ModAction::SetCooldown { .. }
        | ModAction::SetAnimationFrozen { .. }
        | ModAction::FaceTarget { .. }
        | ModAction::SetLocalVar { .. }
        | ModAction::SetPaused { by_player: false, .. } => apply_action_world_only(f.game.world, action),
        ModAction::SetPaused {
            paused,
            by_player: true,
        } => {
            user_set_paused(&mut f.game, *paused);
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
        ModAction::RemoveEffectType { creature, effect_type } => {
            let kind = *effect_type;
            remove_effects_where(&mut f.game, *creature, |e| e.kind == kind);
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
        ModAction::SetPlotFlag {
            plot,
            flag,
            value,
            call_script,
        } => {
            let hero = f.game.world.hero();
            flags::set_plot_flag(&mut f.game, plot, *flag, *value, hero, *call_script);
        }
        ModAction::ApplyEffect(spec) => {
            paragon_core::game::effects::engine_adds::apply_mod_effect(
                &mut f.game,
                spec.target,
                spec.creator,
                spec.effect_type,
                spec.duration_type,
                spec.duration_secs,
                spec.ability_id,
                &spec.ints,
                &spec.floats,
                &spec.strings,
            );
        }
        ModAction::SpawnObject {
            object_type,
            template,
            position,
            facing,
            override_script,
        } => {
            let controlled = selection::controlled(f.game.world.party_state());
            let area = f.game.world.place(controlled).map_or(OBJECT_INVALID, |p| p.area);
            let loc = Location {
                area,
                position: *position,
                facing: *facing,
                orientation: None,
            };
            create::create_object(&mut f.game, *object_type, template, loc, override_script, true, 0);
        }
        ModAction::DestroyObject { object, delay_ms } => {
            if let Some(obj) = f.game.world.object(*object) {
                if obj.kind == ObjectType::Item {
                    inventory::for_script_destroy_object(&mut f.game, *object, *delay_ms);
                } else {
                    destroy::queue(f.game.world, *object, *delay_ms);
                }
            }
        }
        ModAction::GiveItem {
            target,
            resref,
            count,
            tag,
        } => {
            inventory::create_items(&mut f.game, resref, *target, *count, tag, true);
        }
        ModAction::SetAbility {
            creature,
            ability,
            granted,
        } => {
            if *granted {
                add_ability(&mut f.game, *creature, *ability, None, Acquisition::Live);
            } else {
                remove_creature_ability(&mut f.game, *creature, *ability);
            }
        }
        ModAction::RunScript { script, target } => {
            let loaded = f.game.scripts.as_deref_mut().and_then(|scripts| scripts.load(script));
            if let Some(loaded) = loaded {
                let _ = events::run_event(f, &loaded, *target, EventData::new(0));
            }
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
            world.set_paused(*paused, false);
        }
        ModAction::FaceTarget { creature, target } => {
            face_target_creature(world, *creature, *target);
        }
        ModAction::SetLocalVar { object, name, value } => {
            if let Some(state) = world.script_state_mut(*object) {
                match value {
                    LocalVarValue::Int(v) => {
                        state.locals.ints.insert(name.clone(), *v);
                    }
                    LocalVarValue::Float(v) => {
                        state.locals.floats.insert(name.clone(), *v);
                    }
                    LocalVarValue::String(v) => {
                        state.locals.strings.insert(name.clone(), v.clone());
                    }
                    LocalVarValue::Object(v) => {
                        state.locals.objects.insert(name.clone(), *v);
                    }
                }
            }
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
        | ModAction::PlayCreatureAnimation { .. }
        | ModAction::SetPlotFlag { .. }
        | ModAction::ApplyEffect(_)
        | ModAction::SpawnObject { .. }
        | ModAction::DestroyObject { .. }
        | ModAction::GiveItem { .. }
        | ModAction::SetAbility { .. }
        | ModAction::RunScript { .. } => {}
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
    let ecs = w.ecs_mut();
    ecs.insert_resource(Install(crate::test_support::empty_install()));
    ecs.insert_resource(cache);
    crate::scripting::refresh_script_host_now(ecs);
    let mut actions = ModActions::default();
    actions.poke_ai(id);
    ecs.insert_resource(actions);
    flush_pre_tick_mod_actions(ecs);
    assert_eq!(w.script_state(id).unwrap().locals.objects.get("owner"), Some(&id));
}

#[test]
fn world_actions_with_and_without_scripts_preserve_effects_and_pause_source() {
    use paragon_core::world::state::object::ObjectType;

    use paragon_core::game::abilities::giving::{Acquisition, add_ability};
    struct ItemAbility;
    impl paragon_core::world::game::Data for ItemAbility {
        fn m2da_int(&self, _: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (row == 7 && column == "AbilityType").then_some(4)
        }
    }

    for scripted in [false, true] {
        for by_player in [false, true] {
            let mut w = RulesWorld::default();
            let id = w.add(ObjectType::Creature, "npc", "", w.module(), default());
            let target = w.add(ObjectType::Creature, "target", "", w.module(), default());
            w.place_mut(target).unwrap().position.x = -1.0;
            // SetCooldown updates the timer created when a creature acquires the ability.
            let item = w.add(ObjectType::Item, "item", "", w.module(), default());
            let mut f = paragon_core::scripting::delivery::functions(&mut w);
            f.game.tables = &ItemAbility;
            assert!(add_ability(&mut f.game, id, 7, Some(item), Acquisition::FromSave));
            let ecs = w.ecs_mut();
            if scripted {
                ecs.insert_resource(crate::world::level::Install(crate::test_support::empty_install()));
                ecs.init_resource::<crate::scripting::ScriptCache>();
            }
            let mut actions = ModActions::default();
            actions.display_floaty(id, "test", 42);
            actions.set_cooldown(id, 7, "item", 1.5, 3.0);
            actions.set_animation_frozen(id, true);
            actions.face_target(id, target);
            actions.set_paused(true, by_player);
            ecs.insert_resource(actions);
            flush_pre_tick_mod_actions(ecs);

            assert_eq!(
                w.interface().floaties,
                [FloatyRequest::Message {
                    object: id,
                    text: "test".into(),
                    style: 0,
                    colour: 42,
                    duration: 2.0,
                }]
            );
            let cd = &w.abilities(id).unwrap().cooldowns().entries()[0];
            assert_eq!(
                (cd.ability(), cd.tag(), cd.left(), cd.duration()),
                (7, "item", 1.5, 3.0)
            );
            assert!(w.creature(id).unwrap().animation_paused);
            assert!((w.place(id).unwrap().facing() - 90.0).abs() < 0.001);
            assert!(w.paused());
            assert_eq!(w.user_paused(), scripted && by_player);
        }
    }
}

#[test]
fn mod_actions_apply_locals_effects_abilities_scripts_and_destroy() {
    use crate::scripting::ScriptCache;
    use crate::world::level::Install;
    use paragon_core::scripting::commands::names::SET_LOCAL_INT;
    use paragon_core::scripting::machine::{Op, Script};
    use paragon_core::scripting::value::Value;
    use paragon_plugin::actions::EffectSpec;

    let mut w = RulesWorld::default();
    let npc = w.add(ObjectType::Creature, "npc", "", w.module(), default());
    let hero = w.hero();
    w.script_state_mut(npc)
        .unwrap()
        .locals
        .ints
        .declare("SCRIPT_RAN".into(), 0);
    let cache = ScriptCache::holding(Script::assemble(
        "mod_ping",
        vec![
            Op::Const(Value::Int(99)),
            Op::Const(Value::String("SCRIPT_RAN".into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            Op::Retn,
        ],
    ));
    let ecs = w.ecs_mut();
    ecs.insert_resource(Install(crate::test_support::empty_install()));
    ecs.insert_resource(cache);
    crate::scripting::refresh_script_host_now(ecs);

    let mut actions = ModActions::default();
    actions.set_local_var(npc, "COUNTER", LocalVarValue::Int(42));
    actions.set_local_var(npc, "RATIO", LocalVarValue::Float(1.25));
    actions.set_local_var(npc, "LABEL", LocalVarValue::String("boss".into()));
    actions.set_local_var(npc, "MASTER", LocalVarValue::Object(hero));
    actions.apply_effect(EffectSpec {
        target: npc,
        creator: hero,
        effect_type: paragon_types::constants::effect::DAMAGE,
        duration_type: paragon_types::constants::effect::DURATION_INSTANT,
        duration_secs: 0.0,
        ability_id: 10001,
        ints: vec![4],
        floats: vec![15.0],
        strings: Vec::new(),
    });
    actions.run_script("mod_ping", npc);
    actions.destroy_object(npc, 500);
    ecs.insert_resource(actions);
    flush_pre_tick_mod_actions(ecs);

    let ss = w.script_state(npc).unwrap();
    assert_eq!(ss.locals.ints.get("COUNTER"), Some(&42));
    assert!(ss.locals.ints.is_changed("COUNTER"));
    assert_eq!(ss.locals.floats.get("RATIO"), Some(&1.25));
    assert_eq!(ss.locals.strings.get("LABEL").map(String::as_str), Some("boss"));
    assert_eq!(ss.locals.objects.get("MASTER"), Some(&hero));
    assert_eq!(ss.locals.ints.get("SCRIPT_RAN"), Some(&99));

    let dmg = w.mod_core_events_mut().take_damage_dealt();
    assert_eq!(dmg.len(), 1);
    assert_eq!((dmg[0].attacker, dmg[0].target, dmg[0].damage_type), (hero, npc, 4));
    assert!((dmg[0].amount - 15.0).abs() < 1e-4);

    assert!(
        w.pending_events()
            .iter()
            .any(|&(to, q)| to == npc && q.event.plain == Some(paragon_core::world::destroy::DESTROY_EVENT)),
        "DestroyObject action must queue vanilla destroy event"
    );
}
