//! The remote control's game control: quit, pause, travel, an object made, a creature selected, events and
//! script commands sent, a placeable used, the hero made.

use crate::conversation::dialogue::talks::Talks;
use crate::remote::inspection::object_json;
use crate::remote::{bad, float3, object_of, param};
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::scripting::commands::NO_PERM_DEATH_CLEAR;
use serde_json::{Value, json};

/// Quits, as closing the window does.
pub(super) fn quit(In(_): In<Option<Value>>, world: &mut World) -> BrpResult {
    world.write_message(AppExit::Success);
    Ok(json!({ "quitting": true }))
}

/// An object made in the area shown, bare (no template read: CreateObject's own work), for trying
/// what draws objects made after an area's load: `template` (a .utc or .utp name), `placeable`
/// true for a placeable, `at` [x, y, z] in the game's axes (the hero's place by default).
pub(super) fn spawn(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let template = param(&params, "template")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("spawn wants a template"))?
        .to_owned();
    let placeable = param(&params, "placeable").and_then(Value::as_bool).unwrap_or(false);
    let facing = param(&params, "facing").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let group = param(&params, "group").and_then(Value::as_i64);
    let (area, here) = {
        let script = &world.resource::<ScriptWorld>().0;
        script
            .get(script.hero())
            .map(|h| (h.area, h.position))
            .ok_or_else(|| bad("no hero"))?
    };
    let at = float3(param(&params, "at")).unwrap_or(here.to_array());
    let kind = if placeable { 512 } else { 32 };
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let id = world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                let l = paragon_core::game::commands::Location {
                    area,
                    position: paragon_core::math::Vec3::from_array(at),
                    facing,
                    orientation: None,
                };
                // As the script's CreateObject does (no bNoPermDeath):
                paragon_core::world::objects::create::create_object(
                    &mut f.game,
                    kind,
                    &template,
                    l,
                    "",
                    true,
                    NO_PERM_DEATH_CLEAR,
                ) // CALL 0x00687830 at 0x00669705
            })
        })
    });
    if let Some(h) = param(&params, "hostile").and_then(Value::as_array) {
        let n = |i: usize| h.get(i).and_then(Value::as_i64).unwrap_or(0) as i32;
        let on = h.get(2).and_then(Value::as_bool).unwrap_or(true);
        world.resource_mut::<ScriptWorld>().0.set_hostile(n(0), n(1), on);
    }
    if let Some(g) = group {
        let script = &mut world.resource_mut::<ScriptWorld>().0;
        if let Some(o) = script.get_mut(id) {
            o.allegiance.group = g as i32;
            paragon_core::game::combat::perception::cache_hostility(script, id);
        }
    }
    Ok(json!({ "object": id }))
}

/// Selects a creature, as a left click on it does (hud.rs): by `id`, or `tag`; none with neither.
pub(super) fn select(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let id = match (
        param(&params, "id").and_then(Value::as_u64),
        param(&params, "tag").and_then(Value::as_str),
    ) {
        (Some(id), _) => Some(id as u32),
        (None, Some(tag)) => Some(object_of(world, tag)?),
        (None, None) => None,
    };
    world.resource_mut::<crate::ui::hud::Selected>().0 = id;
    Ok(json!({ "selected": id }))
}

/// An area transition to `area` at the waypoint tagged `waypoint`, as DoAreaTransition asks one (with `hint`, as SetLoadHint before it).
pub(super) fn travel(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let area = param(&params, "area")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("travel wants an area"))?;
    let waypoint = param(&params, "waypoint").and_then(Value::as_str).unwrap_or("");
    // `hint`: a row of the load hints' 2DA (`table`, 206 by default), as the scripts' SetLoadHint gives one before a transition.
    let hint = param(&params, "hint").and_then(Value::as_i64);
    let table = param(&params, "table").and_then(Value::as_i64).unwrap_or(206);
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let mut script = world.resource_mut::<ScriptWorld>();
    if let Some(hint) = hint {
        // As SetLoadHint resolves it at the call (core's `set_load_hint`, 0x00660EE0): the row's StrRef, the earlier hint
        // kept for a table or row not found.
        let data = crate::scripting::install_data::InstallData::new(&install, None);
        if let Some(strref) = paragon_core::gui::script_commands::set_load_hint(&data, table as i32, hint as i32) {
            script.0.interface.load_hint = Some(strref);
        }
    }
    script
        .0
        .ask_area_transition(area, waypoint, paragon_core::scripting::value::OBJECT_INVALID);
    Ok(json!({ "area": area, "waypoint": waypoint }))
}

/// Sends an object an event of a type (its ints and objects as given), delivered this frame.
/// Runs a script of the install at once (`scripting::run_now`, as RunScript runs one), for a test of what a script command
/// asks of the host: `{script, tag?}`, the caller the object of that tag (`#module` by default).
pub(super) fn run(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let name = param(&params, "script")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("run wants a script"))?
        .to_owned();
    let caller = object_of(
        world,
        param(&params, "tag").and_then(Value::as_str).unwrap_or("#module"),
    )?;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let result = world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            crate::scripting::run_now(&mut script, &install, &mut cache, Some(&talks), &name, caller)
        })
    });
    match result {
        Ok(value) => Ok(json!({ "script": name, "caller": caller, "result": value })),
        Err(e) => Err(bad(e)),
    }
}

/// Debug: one script command called as a script would, for comparing with Eluvian's `script` over the same arguments: `command`
/// its number, `args` in the command's own order, each `{"int": 1}`, `{"float": 1.0}`, `{"string": "a"}` or `{"object": 130}`.
/// The cells it leaves on the stack, as text.
pub(super) fn script_command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    use paragon_core::scripting::{
        machine::{Machine, Op, Script},
        value::Value as Cell,
    };
    let command = param(&params, "command")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("script wants a command number"))? as u16;
    let args = param(&params, "args")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    // The compiler pushes the last argument first, so the first is on top.
    let mut ops = Vec::with_capacity(args.len() + 2);
    for arg in args.iter().rev() {
        if let Some([x, y, z]) = arg
            .get("vector")
            .and_then(Value::as_array)
            .map(|v| std::array::from_fn(|i| v.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32))
        {
            // A vector is three floats, x first, one argument.
            ops.extend([x, y, z].map(|f| Op::Const(Cell::Float(f))));
            continue;
        }
        let cell = if let Some(i) = arg.get("int").and_then(Value::as_i64) {
            Cell::Int(i as i32)
        } else if let Some(f) = arg.get("float").and_then(Value::as_f64) {
            Cell::Float(f as f32)
        } else if let Some(s) = arg.get("string").and_then(Value::as_str) {
            Cell::String(s.into())
        } else if let Some(o) = arg.get("object").and_then(Value::as_u64) {
            Cell::Object(o as u32)
        } else {
            return Err(bad(format!("script: an argument of no kind: {arg}")));
        };
        ops.push(Op::Const(cell));
    }
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("remote", ops));
    let caller = world
        .get_resource::<ScriptWorld>()
        .map(|w| paragon_core::game::party::selection::controlled(&w.0))
        .unwrap_or(0);
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let result = world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut scripts = world.resource_mut::<ScriptWorld>();
            crate::scripting::with_functions(&mut scripts, &install, &mut cache, Some(&talks), |f| {
                let mut machine = Machine::default();
                machine.caller = caller;
                machine
                    .run(&script, f)
                    .map(|()| machine.stack().iter().map(|c| format!("{c:?}")).collect::<Vec<_>>())
            })
        })
    });
    match result {
        Ok(stack) => Ok(json!({ "stack": stack })),
        Err(e) => Err(bad(e.to_string())),
    }
}

pub(super) fn event(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("event wants a tag"))?;
    let object = object_of(world, tag)?;
    let kind = param(&params, "type")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("event wants a type"))?;
    let ints = param(&params, "ints")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_i64).map(|i| i as i32).collect())
        .unwrap_or_default();
    // `delay`: seconds from now (a pending event, as DelayCommand's, for a test of the saves' event queue).
    let delay = param(&params, "delay").and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    let mut e = paragon_core::scripting::events::EventData::new(kind as i32);
    e.target = object;
    e.creator = script.hero();
    // `creator`: an object's id (or a tag) for the event's creator, as an attacker is the ATTACKED event's.
    if let Some(c) = param(&params, "creator") {
        e.creator = match (c.as_u64(), c.as_str()) {
            (Some(id), _) => id as u32,
            (_, Some(tag)) => script
                .by_tag(tag, 0)
                .ok_or_else(|| bad(format!("no object tagged {tag}")))?,
            _ => e.creator,
        };
    }
    if let Some(list) = param(&params, "objects").and_then(Value::as_array) {
        e.data
            .set_objects(list.iter().filter_map(Value::as_u64).map(|id| id as u32).collect());
    }
    e.data.set_ints(ints);
    if delay == 0.0 {
        // As a script's SignalEvent with its immediate flag (`AIMaster::DeliverNow` 0x0064AD80): the handler has run when
        // this answers, in a paused game and in a mode that does not run the world too.
        script.deliver_now(object, e, None);
    } else {
        let at = script.world_ms() + (delay * 1000.0) as i64;
        script.queue_to(
            object,
            paragon_core::scripting::events::Queued {
                at,
                event: e,
                script: None,
            },
        );
    }
    Ok(json!({ "object": object }))
}

/// Pauses or goes on as the game's own toggle does (`CClientExoApp::SetPaused` 0x005D6740, byPlayer 0: a training mode
/// refuses an unpause); the clock follows at the next frame's head. Answers the pause as it now stands.
pub(super) fn pause(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let asked = param(&params, "paused").and_then(Value::as_bool).unwrap_or(true);
    let mut script = world.resource_mut::<crate::scripting::ScriptWorld>();
    script.0.set_paused(asked);
    Ok(json!({ "paused": script.0.paused() }))
}

/// Makes the hero as character creation does: `race` (1 dwarf, 2 elf, 3 human), `gender` (1 male, 2
/// female), `class` (1 warrior, 2 wizard, 3 rogue), `background` (1 Dalish, 2 commoner, 3 city, 4
/// magi, 5 noble), `name`, `soundSet`, `attributes` [[property, points], ...], `abilities` [id, ...].
/// Answers what the scripts logged and the hero after.
pub(super) fn chargen(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let int = |name: &str, default: i32| {
        param(&params, name)
            .and_then(Value::as_i64)
            .map_or(default, |v| v as i32)
    };
    let pairs = |name: &str| -> Vec<(i32, i32)> {
        param(&params, name)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|p| Some((p.get(0)?.as_i64()? as i32, p.get(1)?.as_i64()? as i32)))
                    .collect()
            })
            .unwrap_or_default()
    };
    let c = paragon_core::game_modes::chargen::Chargen {
        gender: int("gender", 1),
        race: int("race", 3),
        class: int("class", 2),
        background: int("background", 4),
        sound_set: param(&params, "soundSet")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        attributes: pairs("attributes"),
        abilities: param(&params, "abilities")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_i64).map(|v| v as i32).collect())
            .unwrap_or_default(),
        name: param(&params, "name").and_then(Value::as_str).unwrap_or("").to_owned(),
        exit: None,
    };
    let log = world.resource_scope(|world, mut script_world: Mut<ScriptWorld>| {
        world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
            let install = world.resource::<crate::world::level::Install>().0.clone();
            let talks = world.get_resource::<Talks>();
            crate::scripting::chargen::make_character(&mut script_world, &install, &mut cache, talks, &c)
        })
    });
    let log = log.map_err(bad)?;
    let hero = world.resource::<ScriptWorld>().0.hero();
    let mut answer = object_json(world, hero);
    answer["log"] = json!(log);
    Ok(answer)
}

/// Uses a placeable (`tag`) as the hero would: EVENT_TYPE_USE to its script.
pub(super) fn use_placeable(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    // sf-creatures: or by `id`, for one of several sharing a tag (the basement's doors).
    let object = match param(&params, "id").and_then(Value::as_u64) {
        Some(id) => id as u32,
        None => object_of(
            world,
            param(&params, "tag")
                .and_then(Value::as_str)
                .ok_or_else(|| bad("use wants a tag or an id"))?,
        )?,
    };
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            let hero = script.0.hero();
            crate::world::interact::use_object(&mut script, &install, &mut cache, Some(&talks), object, hero);
        })
    });
    Ok(json!({ "object": object }))
}
