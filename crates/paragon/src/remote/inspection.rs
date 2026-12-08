//! The remote control's inspection: the creatures, an object in full, the snapshot, the log, the script trace.

use crate::remote::{bad, float3, game, object_of, param, param_f64, param_i64, param_str, param_u64};
use crate::scripting::{Draws, ScriptTrace, rules};
use crate::world::level::hero::Walker;
use bevy::ecs::component::Mutable;
use bevy::prelude::*;
use bevy::remote::{BrpError, BrpResult};
use paragon_core::game::commands::mirror_facing;
use paragon_core::game::{
    abilities::held::Abilities,
    combat::CreatureData,
    commands::queue::Orders,
    items::{ItemData, list_item_location::Holdings},
    party::PartyData,
};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::{GameMode, Interface};
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::{
    World as RulesWorld, WorldState,
    plots::Plots,
    properties::set::CreatureProperties,
    state::{
        activity::Activity,
        death_effect::Deaths,
        effects_holder::Effects,
        movement_controller::Placed,
        object::{Object, ObjectType, model_state::ModelState, place::Place},
        object_table::Objects,
        script_variables::ScriptState,
        standing::Standing,
        timer::WorldClock,
    },
};
use serde_json::{Value, json};

/// An object's component, addressed by the id used in remote commands.
pub(super) fn object_component<T: Component>(world: &World, id: u32) -> Option<&T> {
    world.get(world.resource::<Objects>().entity(id)?)
}

pub(super) fn object_component_mut<T: Component<Mutability = Mutable>>(
    world: &mut World,
    id: u32,
) -> Option<Mut<'_, T>> {
    let entity = world.resource::<Objects>().entity(id)?;
    world.get_mut(entity)
}

/// Every creature of the script world placed in the area: id, tag, place, facing, its command
/// under way and how many wait, its ambient state, whether it has a conversation.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn creatures(
    In(params): In<Option<Value>>,
    world: &World,
    placed: Query<(&Draws, Option<&Walker>)>,
) -> BrpResult {
    let near = float3(param(params.as_ref(), "near"));
    let radius = param_f64(params.as_ref(), "radius").map(|r| r as f32);
    let script = rules::rules(world);
    let ground = crate::movement::ground::Ground::walk_of(world);
    let rooms = world.resource::<crate::world::rooms::RoomVisibility>();
    let mut out = Vec::new();
    for (draws, walker) in &placed {
        let (Some(id), Some(o), Some(place), Some(state)) = (
            draws.id(world),
            world.get::<Object>(draws.0),
            world.get::<Place>(draws.0),
            world.get::<ScriptState>(draws.0),
        ) else {
            continue;
        };
        let dialog = o.dialog.is_set().then_some(o.dialog.conversation.as_str());
        let orders = world.get::<Orders>(draws.0);
        let activity = world.get::<Activity>(draws.0);
        // Its room and that room's seen state (0 never, 1 in view, 2 seen before) and darkness, as Eluvian's creatures
        // tool gives them (rooms.rs); `shown` is false for one the room visibility culls.
        let room = ground.and_then(|g| g.room_of(script, id));
        let seen = room
            .and_then(|r| rooms.state_of(r))
            .map(paragon_core::world::rooms::RoomSeen::number);
        if let (Some(c), Some(r)) = (near, radius)
            && place
                .position
                .xy()
                .distance_squared(paragon_core::math::Vec2::new(c[0], c[1]))
                > r * r
        {
            continue;
        }
        out.push(json!({
            "id": id,
            "tag": o.tag,
            "position": place.position.to_array(),
            "facing": mirror_facing(place.facing()),
            "active": activity.is_some_and(|a| a.active),
            "script": state.script,
            "command": orders.and_then(|q| q.current.as_ref()).map(|c| json!({ "kind": c.kind, "ints": c.ints, "floats": c.floats, "objects": c.objects })),
            "queued": orders.map_or(0, |q| q.commands.len()),
            "ambient": state.locals.ints.get("AMBIENT_SYSTEM_STATE"),
            "room": room,
            "seen": seen,
            "dark": room.map(|r| rooms.dark_of(r)),
            "shown": paragon_core::world::creature::room_visibility::shown_in_its_room(script, rooms, id),
            "conversation": dialog,
            // The walker's speed, which the walk cycle is rated from (the controller's, `MovementAnimController`
            // [+0x134]).
            "speed": walker.map(|w| w.speed),
        }));
    }
    Ok(json!({ "creatures": out }))
}

/// An object in full: its tag, template, place, script, state, locals, properties, abilities and
/// effects, and the area transition asked for if any. By `tag`, `id`, or the hero with neither.
/// With `script`, its event script is set first (for trying a creature with another script), and
/// with `appearance` its appearance, with `at` its place.
pub(super) fn object(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let id = match (param_str(params.as_ref(), "tag"), param_u64(params.as_ref(), "id")) {
        (Some(tag), _) => object_of(world, tag)?,
        (None, Some(id)) => id as u32,
        (None, None) => world.resource::<WorldState>().hero(),
    };
    if let Some(script) = param_str(params.as_ref(), "script")
        && let Some(mut o) = object_component_mut::<ScriptState>(world, id)
    {
        o.script = script.to_owned();
    }
    // With `state` ({name: int}), those of its state are set first (combat_state, for trying a
    // creature's stance); only the combat record's words and the records' paths.
    if let Some(Value::Object(states)) = param(params.as_ref(), "state")
        && let Some(entity) = world.resource::<Objects>().entity(id)
        && world.get::<Object>(entity).is_some()
    {
        for (name, value) in states {
            let Some(v) = value.as_i64() else { continue };
            // The combat record's words (combat_state, drawn_main, ...) are its own, written as given.
            if world
                .get_mut::<CreatureData>(entity)
                .is_some_and(|mut c| c.combat.set_word(name, v as i32))
            {
                continue;
            }
            // A field of the object's records by its path (its standing's `allegiance.group` or its own), of the
            // records of where it is (`placement.manual`), of its model's (`scene.always_visible`), of its holdings'
            // (`purse.money`) or of its activity's (`ai_level.level`), stored as it is; any other name is none of the
            // object's.
            let v = paragon_core::world::state::record::Value::Int(v as i32);
            if world
                .get_mut::<Standing>(entity)
                .is_some_and(|mut s| s.set_field(name, v.clone()))
                || world
                    .get_mut::<Object>(entity)
                    .is_some_and(|mut o| o.set_field(name, v.clone()))
                || RulesWorld::from_ecs_mut(world).set_kind_part_field(id, name, v.clone())
                || world
                    .get_mut::<Place>(entity)
                    .is_some_and(|mut at| at.set_field(name, v.clone()))
                || world
                    .get_mut::<ModelState>(entity)
                    .is_some_and(|mut m| m.set_field(name, v.clone()))
                || world
                    .get_mut::<Holdings>(entity)
                    .is_some_and(|mut h| h.set_field(name, v.clone()))
            {
                continue;
            }
            if let Some(mut a) = world.get_mut::<Activity>(entity) {
                a.set_field(name, v);
            }
        }
    }
    // With `at` ([x, y, z], the game's), it is put there at once (for trying places, as the room visibility's).
    if let Some(at) = float3(param(params.as_ref(), "at"))
        && let Some(mut place) = object_component_mut::<Place>(world, id)
    {
        place.position = paragon_core::math::Vec3::from_array(at);
        world.write_message(Placed { object: id });
    }
    // With `appearance`, its apr_base row is set first, as SetAppearanceType does (a shape taken).
    if let Some(appearance) = param_i64(params.as_ref(), "appearance")
        && let Some(mut m) = object_component_mut::<ModelState>(world, id)
    {
        m.appearance = appearance as i32;
    }
    Ok(object_json(world, id))
}

/// A record's value as the remote prints it: a held record as an object of its fields by name, an unset value as null.
fn record_json(v: &paragon_core::world::state::record::Value) -> Value {
    use paragon_core::world::state::record::Value as V;
    match v {
        V::Flag(b) => json!(b),
        V::Int(i) => json!(i),
        V::Object(o) => json!(o),
        V::MaybeInt(i) => json!(i),
        V::MaybeFlag(b) => json!(b),
        V::Text(t) => json!(t),
        V::Tlk(t) => json!({ "strref": t.strref, "text": t.text }),
        V::Float(f) => json!(f),
        V::Floats(f) => json!(f),
        V::Record(fields) => Value::Object(fields.iter().map(|(n, v)| ((*n).to_owned(), record_json(v))).collect()),
    }
}

pub(super) fn object_json(world: &World, id: u32) -> Value {
    use paragon_core::world::properties::PropertyValue;

    let script = rules::rules(world);
    let Some(entity) = world.resource::<Objects>().entity(id) else {
        return Value::Null;
    };
    let Ok(object) = world.get_entity(entity) else {
        return Value::Null;
    };
    let (Some(o), Some(effects), Some(place), Some(state), Some(model), Some(known), Some(own), Some(held)) = (
        object.get::<Object>(),
        object.get::<Effects>(),
        object.get::<Place>(),
        object.get::<ScriptState>(),
        object.get::<ModelState>(),
        object.get::<Abilities>(),
        object.get::<CreatureProperties>(),
        object.get::<Holdings>(),
    ) else {
        return Value::Null;
    };
    let listed = &effects.0;
    let activity = object.get::<Activity>();
    let orders = object.get::<Orders>();
    // Each property the creature holds its own copy of: [id, value kind, value] for its base, current and modifier.
    let values = [
        (2, PropertyValue::Base),
        (3, PropertyValue::Current),
        (4, PropertyValue::Modifier),
    ];
    let properties: Vec<_> = own
        .written_ids()
        .into_iter()
        .flat_map(|p| values.map(|(k, value)| json!([p, k, script.property(id, p, value)])))
        .collect();
    let mut abilities: Vec<_> = known.iter().copied().collect();
    abilities.sort_unstable();
    // A creature's own fields; an object of another class has none, and answers null for each.
    let creature = object.get::<CreatureData>();
    // Its records (its standing's and its own), those of where it is, its model's, its activity's and its holdings',
    // each by its name, as their declarations give them.
    let records: Vec<_> = script
        .object_records(id)
        .unwrap_or_default()
        .into_iter()
        .chain(place.records())
        .chain(model.records())
        .chain(activity.into_iter().flat_map(Activity::records))
        .chain(held.records())
        .collect();
    json!({
        "id": id,
        "tag": o.tag,
        "template": o.resref,
        "area": place.area,
        "position": place.position.to_array(),
        "appearance": model.appearance,
        "active": activity.is_some_and(|a| a.active),
        "script": state.script,
        // A creature's combat record's words (the object's other fields are its records, below).
        "state": creature
            .map(|c| c.combat.words())
            .into_iter()
            .flatten()
            .collect::<std::collections::BTreeMap<_, _>>(),
        // Its records, each by its name, as their declarations give them.
        "records": record_json(&paragon_core::world::state::record::Value::Record(records)),
        "ints": state.locals.ints.iter().collect::<std::collections::BTreeMap<_, _>>(),
        "strings": state.locals.strings.iter().collect::<std::collections::BTreeMap<_, _>>(),
        "resources": state.locals.resources.iter().collect::<std::collections::BTreeMap<_, _>>(),
        "properties": properties,
        "abilities": abilities,
        // sf-objects: its perception list and modal abilities on (paragon-core's combat.rs).
        "perceived": creature.map(|c| c.perception.perceived().collect::<Vec<_>>()),
        // Its threat table, [enemy, value] in the order the AI reads it (GetThreatEnemy, GetThreatValueByObjectID).
        "threat": creature.map(|c| c.combat.threat().entries().iter().map(|e| json!([e.enemy(), e.hatred()])).collect::<Vec<_>>()),
        "modal": creature.map(|c| &c.modal),
        // The command queue (kind, id) behind the current one, and whether the current one is finished.
        "queue": orders.map(|q| q.commands.iter().map(|c| json!([c.kind, c.id])).collect::<Vec<_>>()),
        "finished": orders.is_some_and(|q| q.current.is_some() && q.sub_actions.is_empty()),
        "effects": listed.with_invalid().len(),
        // Each effect's type and source ability, for looking at what the AI's conditions see.
        "effect_kinds": listed.valid().map(|e| json!([e.kind, e.ability])).collect::<Vec<_>>(),
        // Ability cooldowns running: [ability, item tag, seconds left].
        "cooldowns": known
            .cooldowns()
            .entries()
            .iter()
            .filter(|c| c.left() > 0.0)
            .map(|c| json!([c.ability(), c.tag(), c.left()]))
            .collect::<Vec<_>>(),
        // The properties as GetCreatureProperty answers them: id -> [total, current] (current -1 where it has none).
        "totals": (1..=60)
            .map(|p| (
                p.to_string(),
                json!([script.property(id, p, paragon_core::world::properties::PropertyValue::Total), script.property(id, p, paragon_core::world::properties::PropertyValue::Current)]),
            ))
            .collect::<serde_json::Map<_, _>>(),
        // The same with each effect's duration type, length and seconds left (none while it has no end), for
        // comparing an effect's time with the game's (Eluvian's `creature` effects).
        "effect_list": listed
            .valid()
            .map(|e| json!({
                "kind": e.kind,
                "ability": e.ability,
                "creator": e.creator,
                "durationType": e.duration_type,
                "duration": f64::from(e.duration_ms) / 1000.0,
                "remaining": e.remaining_ms().map(|ms| f64::from(ms) / 1000.0),
                // The visual effects row it shows while held (its EFFECT_INTEGER_VFX, 0x0079FC10), if any.
                "vfx": e.shown_row(),
            }))
            .collect::<Vec<_>>(),
        // Items (paragon-core's items.rs): equipped by slot, the backpack, each by id and
        // template; an item's own holder and stack.
        "equipped": held
            .equipped
            .iter()
            .map(|(slot, i)| (slot.to_string(), json!({ "id": i, "template": object_component::<Object>(world, *i).map(|i| &i.resref) })))
            .collect::<serde_json::Map<_, _>>(),
        "weaponSets": held.weapon_sets.iter().map(|((set, slot), i)| json!([set, slot, i])).collect::<Vec<_>>(),
        // A member of the party pool's backpack is the party's (`World::pack_of`), its purse too.
        "inventory": script
            .backpack(o.id)
            .iter()
            .map(|i| json!({ "id": i, "template": object_component::<Object>(world, *i).map(|i| &i.resref) }))
            .collect::<Vec<_>>(),
        "money": object_component::<Holdings>(world, script.pack_of(o.id)).map_or(0, |p| p.purse.money),
        // The corpse decay (paragon-core's decay.rs): ms since death, whether the step ran, the fade alpha.
        "decay": json!({ "deadMs": creature.map(|c| c.decay.dead_ms), "stepped": creature.map(|c| c.decay.stepped), "fade": creature.and_then(|c| c.decay.fade), "destroyAt": paragon_core::world::destroy::due_at(script, o.id), "totalMs": world.resource::<Deaths>().decay.total_ms, "limit": paragon_core::game::combat::decay::get_corpse_limit(world.resource::<Interface>().graphics_detail_level) }),
        "maxInventory": script.max_slots(o.id),
        "sharedInventory": script.pack_of(o.id) != o.id,
        "item": object.get::<ItemData>().map(|i| json!({ "owner": i.owner, "baseItem": i.base_item, "material": i.material, "stack": i.stack })),
        // A placeable's state machine (paragon-core's world/objects/placeable.rs): its state, the action a use is
        // carrying out, whether a transition plays, the trap's detected word.
        "placeable": object.get::<Placeable>().map(|p| json!({
            "state": p.state(),
            "actionInUse": p.action_in_use(),
            "transitionPlaying": p.transition_playing(),
            "trapDetected": p.trap_detected(),
        })),
        "areaTransition": script.area_transition_asked().map(|a| (&a.area, &a.waypoint)),
    })
}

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
pub(super) fn snapshot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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
    let script = rules::rules(world);
    let state = world.resource::<WorldState>();
    let party = world.resource::<PartyData>();
    let hero = state.hero();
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
        Some(key) => json!(key),
        None => json!(format!("{id:#x}")),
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
        listed.insert(
            key.clone(),
            json!({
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
                "effects": effects,
            }),
        );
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
        "creatures": listed,
        "party": members,
        "controlled": key_of(controlled),
    });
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
        let mut vars = Vec::new();
        for var in asked {
            let name = var.get("name").and_then(Value::as_str).ok_or_else(|| {
                bad(r#"snapshot: each of `vars` is {"object": "module", "name": "...", "type": "int"}"#)
            })?;
            let object = var.get("object").and_then(Value::as_str).unwrap_or("module");
            let kind = var.get("type").and_then(Value::as_str).unwrap_or("int");
            let id = match object {
                "module" => state.module(),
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
        answer["vars"] = json!(vars);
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
        let hero = world.resource::<WorldState>().hero();
        let values = game(world, |f| {
            plot.flags
                .iter()
                .filter(|flag| !flag.name.is_empty() && flag.id < 512)
                .map(|flag| (flag.name.clone(), json!(f.plot_flag(&plot.guid, flag.id, hero, false))))
                .collect::<serde_json::Map<_, _>>()
        })?;
        plots.insert(name.to_owned(), Value::Object(values));
    }
    Ok(Value::Object(plots))
}

/// The most lines `paragon/log` answers with when `limit` is not given: a page a reader takes in at once.
const LOG_PAGE: u64 = 200;

/// Issue #86: the log's lines as PARAGON_LOG_JSON has them (log_json.rs), each whole: from line `since` (0, the first),
/// of `level` or more severe (error, warn, info, debug, trace), whose target begins with `target`, whose message holds
/// `contains` (without case), at most `limit`. Answers the lines and `next`, the `since` that goes on from them.
pub(super) fn log_lines(In(params): In<Option<Value>>) -> BrpResult {
    let path = crate::log_json::path()
        .ok_or_else(|| bad("PARAGON_LOG_JSON names no file: the log is written as JSON lines only when it does"))?;
    let text = |name: &str| param_str(params.as_ref(), name).map(str::to_owned);
    let level = match text("level") {
        Some(level) => Some(level.parse().map_err(|_| bad(format!("no log level {level}")))?),
        None => None,
    };
    let query = crate::log_json::Query {
        since: param_u64(params.as_ref(), "since").unwrap_or(0) as usize,
        level,
        target: text("target"),
        contains: text("contains"),
        limit: param_u64(params.as_ref(), "limit").unwrap_or(LOG_PAGE) as usize,
    };
    let file = std::fs::File::open(&path).map_err(|e| bad(format!("{}: {e}", path.display())))?;
    let found = crate::log_json::query(std::io::BufReader::new(file), &query)
        .map_err(|e| bad(format!("{}: {e}", path.display())))?;
    Ok(json!({ "lines": found.lines, "next": found.next }))
}

/// The script trace since `after` (a line's number): events delivered and commands begun and ended.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn trace(In(params): In<Option<Value>>, trace: Res<ScriptTrace>) -> BrpResult {
    let after = param_u64(params.as_ref(), "after").unwrap_or(0);
    let lines: Vec<Value> = trace
        .since(after)
        .map(|(n, line)| json!({ "n": n, "line": line }))
        .collect();
    Ok(json!({ "lines": lines, "last": trace.last() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The report mirrors the engine angle as `GetFacing` does: a creature walking +y (engine angle 0) reads 180 and
    /// one walking -y (180) reads 0, as Eluvian's do; along x the two angles agree (#376).
    #[test]
    fn the_facing_reported_is_the_script_facing() {
        assert_eq!(mirror_facing(0.0).abs(), 180.0);
        assert_eq!(mirror_facing(180.0), 0.0);
        assert_eq!(mirror_facing(-90.0), -90.0);
        assert_eq!(mirror_facing(90.0), 90.0);
        assert!((mirror_facing(30.0) - 150.0).abs() < 1e-4);
    }

    #[test]
    fn remote_object_placement_updates_the_component_and_notifies_the_host() {
        let mut world = World::new();
        let id = RulesWorld::install(&mut world).hero();
        world.resource_mut::<Messages<Placed>>().clear();
        let at = [1.0, 2.0, 3.0];
        let answer = object(In(Some(json!({ "id": id, "at": at }))), &mut world).unwrap();

        assert_eq!(answer["position"], json!(at));
        let place = object_component::<Place>(&world, id).unwrap();
        assert_eq!(place.position.to_array(), at);
        let placed = world.resource::<Messages<Placed>>();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed.iter_current_update_messages().next().unwrap().object, id);
    }

    #[test]
    fn snapshot_numbers_duplicate_creatures_in_object_id_order() {
        use paragon_core::scripting::value::OBJECT_INVALID;

        let mut rules = paragon_core::world::World::default();
        for id in [900, 300] {
            let object = rules.add(
                ObjectType::Creature,
                "duplicate",
                "creature",
                OBJECT_INVALID,
                paragon_core::math::Vec3::ZERO,
            );
            rules.rekey(object, id);
        }
        let mut world = World::new();
        rules.move_into(&mut world);
        world.init_resource::<bevy::diagnostic::FrameCount>();

        let answer = snapshot(In(None), &mut world).expect("snapshot");
        assert_eq!(answer["creatures"]["duplicate|creature#0"]["id"], 300);
        assert_eq!(answer["creatures"]["duplicate|creature#1"]["id"], 900);
    }
}
