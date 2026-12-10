//! Capture the current world in Eluvian's snapshot schema.

use super::object_component;
use crate::remote::{bad, game, param, param_str};
use bevy::prelude::*;
use bevy::remote::{BrpError, BrpResult};
use paragon_core::game::{
    combat::CreatureData,
    commands::{mirror_facing, queue::Orders},
    party::PartyData,
};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::GameMode;
use paragon_core::world::plots::flags::plot_flag;
use paragon_core::world::{
    ActiveHero, ActiveModule,
    plots::Plots,
    state::{
        activity::Activity,
        effects_holder::Effects,
        object::{Object, ObjectType, place::Place},
        object_table::Objects,
        script_variables::ScriptState,
        standing::Standing,
        timer::WorldClock,
    },
};
use serde_json::{Value, json};

/// The game mode as Eluvian's snapshot names it (its ModeName over the engine's GameMode, which the scripts' GM_*
/// number the same).
fn mode_name(mode: GameMode) -> &'static str {
    match mode {
        GameMode::Explore => "explore",
        GameMode::Combat => "combat",
        GameMode::Dead => "dead",
        GameMode::Gui => "gui",
        GameMode::Dialog => "dialog",
        GameMode::Cutscene => "cutscene",
        GameMode::FlyCam => "flycam",
        GameMode::Fixed => "fixed",
        GameMode::Pregame => "pregame",
        GameMode::Loading => "loading",
        GameMode::Movie => "movie",
        GameMode::CharGen => "chargen",
        GameMode::PartyPicker => "partypicker",
        GameMode::Invalid => "none",
    }
}

/// One frame's state in Eluvian's snapshot schema ("eluvian/snapshot 1", DAOEluvianMCP #167, its src/game/Snapshot.cpp
/// read field by field), for its snapshot_diff to compare with the game's at the same moment of the same save. Every
/// creature of the hero's area, inactive ones too, keyed `tag|template#k`, k counting that tag and template in the
/// order they were made (the ids' order, as the game's). `plots` [name, ...] adds every named flag of each (a defined
/// flag answered by its plot's script, as GetPartyPlotFlag with nCallScript FALSE does); `vars` [{object, name, type}]
/// adds locals, the object module, area, hero, controlled, a creature's key or an id, the type int, float, string or
/// object; `file` writes it there as well. Not given: the events `cursor`, Paragon having no events bus.
pub(in crate::remote) fn snapshot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    use paragon_core::scripting::value::OBJECT_INVALID;
    use std::collections::HashMap;
    let paused = world.resource::<WorldClock>().paused();
    let frame = world.resource::<bevy::diagnostic::FrameCount>().0;
    // The plots first: a defined flag's read runs its script, which needs the world mutable.
    let plots = match param(params.as_ref(), "plots") {
        None => None,
        Some(Value::Array(names)) => Some(snapshot_plots(world, names.iter().filter_map(Value::as_str))?),
        Some(_) => return Err(bad(r#"snapshot: `plots` lists plots by name, like ["bed000pt_main"]"#)),
    };
    let script = paragon_core::world::World::from_ecs(world);
    let party = world.resource::<PartyData>();
    let hero = world.resource::<ActiveHero>().0;
    let area = object_component::<Place>(world, hero).map_or(OBJECT_INVALID, |h| h.area);
    let creatures: Vec<_> = world
        .resource::<Objects>()
        .iter()
        .filter_map(|(_, entity)| {
            let o = world.get::<Object>(entity)?;
            let place = world.get::<Place>(entity)?;
            (o.kind == ObjectType::Creature && place.area == area).then_some((o, place, entity))
        })
        .collect();
    let mut counts: HashMap<(&str, &str), u32> = HashMap::new();
    let keys: HashMap<u32, String> = creatures
        .iter()
        .map(|(o, _, _)| {
            let k = counts.entry((o.tag.as_str(), o.resref.as_str())).or_default();
            *k += 1;
            (o.id, format!("{}|{}#{}", o.tag, o.resref, *k - 1))
        })
        .collect();
    // A creature of the area by its key, any other object by its id as Eluvian formats one, none as null.
    let key_of = |id: u32| match keys.get(&id) {
        _ if id == OBJECT_INVALID => Value::Null,
        Some(key) => Value::String(key.clone()),
        None => Value::String(format!("{id:#x}")),
    };
    let depletable = |id: u32, p: i32| {
        // PROPERTY_VALUE_CURRENT 3 and PROPERTY_VALUE_TOTAL 1, as Eluvian's Depletable asks them.
        json!({ "current": script.property(id, p, paragon_core::world::properties::PropertyValue::Current), "max": script.property(id, p, paragon_core::world::properties::PropertyValue::Total) })
    };
    let mut listed = serde_json::Map::new();
    for (o, place, entity) in creatures {
        let Some(c) = world.get::<CreatureData>(entity) else {
            continue;
        };
        let key = &keys[&o.id];
        let effects: Vec<Value> = world
            .get::<Effects>(entity)
            .into_iter()
            .flat_map(|effects| effects.0.valid())
            .map(|e| {
                json!({
                    "type": paragon_assets::effect_type_name(e.kind).map_or_else(|| json!(e.kind), |n| json!(n)),
                    "ability": (e.ability > 0).then_some(e.ability),
                    "remaining": e.remaining_ms().map(|ms| f64::from(ms) / 1000.0),
                })
            })
            .collect();
        let mut entry = json!({
            "key": key,
            "id": o.id,
            "tag": o.tag,
            "template": o.resref,
            "name": o.name.text.as_ref(),
            "position": { "x": place.position.x, "y": place.position.y, "z": place.position.z },
            // As Eluvian reads it, GetFacing's default (bMirrorYAxis TRUE): script facing, 180 minus the engine
            // angle that Place::facing holds, in (-180, 180] (DAOLib dev/script_commands/posorient.md, GetFacing).
            "facingDegrees": mirror_facing(place.facing()),
            // PROPERTY_DEPLETABLE_HEALTH 7 and PROPERTY_DEPLETABLE_MANA_STAMINA 8.
            "health": depletable(o.id, 7),
            "stamina": depletable(o.id, 8),
            "dead": script.is_dead(o.id),
            "active": world.get::<Activity>(entity).is_some_and(Activity::is_active),
            "group": world.get::<Standing>(entity).map(|s| s.allegiance.group),
            "combatState": c.combat.state().script_value(),
            "attackTarget": c.combat.attack_target().map_or(Value::Null, key_of),
            "command": world.get::<Orders>(entity).and_then(|q| q.current.as_ref()).map(|c| c.kind),
        });
        entry["effects"] = Value::Array(effects);
        listed.insert(key.clone(), entry);
    }
    let members: Vec<Value> = party.membership.active().iter().copied().map(key_of).collect();
    let controlled = paragon_core::game::party::selection::controlled(party);
    let (day, ms) = world.resource::<WorldClock>().world_timer();
    let mut answer = json!({
        "schema": "eluvian/snapshot 1",
        "source": "paragon",
        "area": object_component::<Object>(world, area).map(|a| &a.tag),
        "mode": mode_name(world.resource::<GameModeController>().mode()),
        "paused": paused,
        // The world timer a save writes and a load restores, in seconds: a day is DAY_MS.
        "gameTime": f64::from(day) * (paragon_core::world::state::timer::DAY_MS / 1000) as f64 + f64::from(ms) / 1000.0,
        "worldTime": { "day": day, "ms": ms },
        "frame": frame,
    });
    answer["creatures"] = Value::Object(listed);
    answer["party"] = Value::Array(members);
    answer["controlled"] = key_of(controlled);
    if let Some(plots) = plots {
        answer["plots"] = plots;
    }
    if let Some(asked) = param(params.as_ref(), "vars") {
        let Some(asked) = asked.as_array() else {
            return Err(bad(
                r#"snapshot: `vars` is [{"object": "module", "name": "...", "type": "int"}, ...]"#,
            ));
        };
        let by_key: HashMap<&str, u32> = keys.iter().map(|(id, key)| (key.as_str(), *id)).collect();
        let mut vars = Vec::with_capacity(asked.len());
        for var in asked {
            let name = var.get("name").and_then(Value::as_str).ok_or_else(|| {
                bad(r#"snapshot: each of `vars` is {"object": "module", "name": "...", "type": "int"}"#)
            })?;
            let object = var.get("object").and_then(Value::as_str).unwrap_or("module");
            let kind = var.get("type").and_then(Value::as_str).unwrap_or("int");
            let id = match object {
                "module" => world.resource::<ActiveModule>().0,
                "area" => area,
                "hero" => hero,
                "controlled" => controlled,
                _ => by_key
                    .get(object)
                    .copied()
                    .or_else(|| {
                        let hex = object.strip_prefix("0x")?;
                        u32::from_str_radix(hex, 16).ok()
                    })
                    .or_else(|| object.parse().ok())
                    .ok_or_else(|| {
                        bad(format!(
                            "snapshot: no object `{object}` for a variable; give module, area, hero, controlled, a \
                             creature's key as this snapshot names it, or an id"
                        ))
                    })?,
            };
            // A variable the object does not keep reads as 0 or empty, as the game's GetLocal* answer it.
            let locals = object_component::<ScriptState>(world, id).map(|o| &o.locals);
            let value = match kind {
                "int" => json!(locals.and_then(|l| l.ints.get(name)).copied().unwrap_or(0)),
                "float" => json!(locals.and_then(|l| l.floats.get(name)).copied().unwrap_or(0.0)),
                "string" => json!(locals.and_then(|l| l.strings.get(name)).map_or("", String::as_str)),
                "object" => key_of(
                    locals
                        .and_then(|l| l.objects.get(name))
                        .copied()
                        .unwrap_or(OBJECT_INVALID),
                ),
                _ => {
                    return Err(bad(format!(
                        "snapshot: a variable's `type` is int, float, string or object, not `{kind}`"
                    )));
                }
            };
            vars.push(json!({ "object": object, "name": name, "type": kind, "value": value }));
        }
        answer["vars"] = Value::Array(vars);
    }
    if let Some(path) = param_str(params.as_ref(), "file") {
        let text = serde_json::to_string_pretty(&answer).map_err(|e| bad(e.to_string()))?;
        std::fs::write(path, text + "\n")
            .map_err(|e| bad(format!("snapshot: `file`: {path} cannot be written: {e}")))?;
        answer["file"] = json!(path);
    }
    Ok(answer)
}

/// The plots asked of a snapshot, {plot: {flag name: set}}: every flag the plot names, its stored flags as kept and its
/// defined ones as its script answers them (GetPartyPlotFlag with nCallScript FALSE, which Eluvian's snapshot calls).
fn snapshot_plots<'a>(world: &mut World, names: impl Iterator<Item = &'a str>) -> Result<Value, BrpError> {
    let mut plots = serde_json::Map::new();
    for name in names {
        let plot = world
            .resource::<Plots>()
            .manager
            .plot(name)
            .cloned()
            .ok_or_else(|| bad(format!("snapshot: no plot {name}")))?;
        let hero = world.resource::<ActiveHero>().0;
        let values = game(world, |f| {
            plot.flags
                .iter()
                .filter(|flag| !flag.name.is_empty() && flag.id < 512)
                .map(|flag| {
                    (
                        flag.name.clone(),
                        json!(plot_flag(&mut f.game, &plot.guid, flag.id, hero, false)),
                    )
                })
                .collect::<serde_json::Map<_, _>>()
        })?;
        plots.insert(name.to_owned(), Value::Object(values));
    }
    Ok(Value::Object(plots))
}
