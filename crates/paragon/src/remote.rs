//! A running Paragon driven from outside (issue #16): the Bevy Remote Protocol's JSON-RPC server
//! with Paragon's own methods, `paragon/*`, shaped like Eluvian's tools where they meet so that a
//! comparison with the game is the same calls against both. Built with the `remote` feature and
//! listening only when PARAGON_REMOTE is set (its value the port, else 15702), on 127.0.0.1.
//! tools/paragon_mcp.py makes them MCP tools.
//!
//! Positions are the game's (x, y, z with z up), as the scripts and Eluvian give them; facings
//! the game's degrees.

use crate::dialogue::{Dialog, Dialogue, DialogueInput, StartConversation, Talks};
use crate::scripting::{ScriptObject, ScriptTrace, ScriptWorld};
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::prelude::*;
use bevy::remote::{BrpError, BrpResult, RemotePlugin, http::RemoteHttpPlugin};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use paragon_script::{CommandData, Location};
use serde_json::{Value, json};

pub struct ParagonRemotePlugin;

impl Plugin for ParagonRemotePlugin {
    fn build(&self, app: &mut App) {
        let Ok(port) = std::env::var("PARAGON_REMOTE") else {
            return;
        };
        let port = port.trim().parse().unwrap_or(bevy::remote::http::DEFAULT_PORT);
        info!("remote control on 127.0.0.1:{port}");
        app.add_plugins((
            RemotePlugin::default()
                .with_method_main("paragon/status", status)
                .with_method_main("paragon/screenshot", screenshot)
                .with_method_main("paragon/camera", camera)
                .with_method_main("paragon/creatures", creatures)
                .with_method_main("paragon/command", command)
                .with_method_main("paragon/event", event)
                .with_method_main("paragon/talk", talk)
                .with_method_main("paragon/dialogue", dialogue)
                .with_method_main("paragon/choose", choose)
                .with_method_main("paragon/pause", pause)
                .with_method_main("paragon/trace", trace),
            RemoteHttpPlugin::default().with_port(port),
        ));
    }
}

fn bad(message: impl Into<String>) -> BrpError {
    BrpError {
        code: -32602,
        message: message.into(),
        data: None,
    }
}

fn param<'a>(params: &'a Option<Value>, name: &str) -> Option<&'a Value> {
    params.as_ref().and_then(|p| p.get(name))
}

fn float3(v: Option<&Value>) -> Option<[f32; 3]> {
    let a = v?.as_array()?;
    let f = |i: usize| a.get(i).and_then(Value::as_f64).map(|x| x as f32);
    Some([f(0)?, f(1)?, f(2).unwrap_or(0.0)])
}

/// Bevy's place for a game's (x, y, z), and back.
fn bevy_space(p: [f32; 3]) -> Vec3 {
    Vec3::new(p[0], p[2], -p[1])
}

fn game_space(v: Vec3) -> [f32; 3] {
    [v.x, -v.z, v.y]
}

/// The object of a tag, in the world.
fn object_of(world: &World, tag: &str) -> Result<u32, BrpError> {
    world
        .resource::<ScriptWorld>()
        .0
        .by_tag(tag, 0)
        .ok_or_else(|| bad(format!("no object tagged {tag}")))
}

/// The frame, the time, whether paused, the area and whether a conversation plays.
fn status(In(_): In<Option<Value>>, world: &mut World) -> BrpResult {
    let time = world.resource::<Time<Virtual>>();
    let (elapsed, paused) = (time.elapsed_secs_f64(), time.is_paused());
    let area = world
        .resource::<crate::level::AreaToShow>()
        .0
        .as_ref()
        .map(|a| a.tag.clone());
    let talking = world.resource::<Dialogue>().is_playing();
    Ok(json!({ "seconds": elapsed, "paused": paused, "area": area, "conversation": talking }))
}

/// Saves the window's next frame to `path` (a PNG); the file appears a frame or two later.
fn screenshot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let path = param(&params, "path")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("screenshot wants a path"))?
        .to_owned();
    world
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path.clone()));
    Ok(json!({ "path": path }))
}

/// Reads the camera, or with `position` and `target` (game coordinates) places it.
fn camera(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let mut cameras = world.query_filtered::<(&mut Transform, Option<&mut FreeCameraState>), With<Camera3d>>();
    let Some((mut at, state)) = cameras.iter_mut(world).next() else {
        return Err(bad("no camera"));
    };
    if let (Some(p), Some(t)) = (float3(param(&params, "position")), float3(param(&params, "target"))) {
        *at = Transform::from_translation(bevy_space(p)).looking_at(bevy_space(t), Vec3::Y);
        if let Some(mut state) = state {
            let (yaw, pitch, _) = at.rotation.to_euler(EulerRot::YXZ);
            state.yaw = yaw;
            state.pitch = pitch;
        }
    }
    let forward = at.forward();
    Ok(json!({
        "position": game_space(at.translation),
        "forward": game_space(*forward),
    }))
}

/// Every creature of the script world placed in the area: id, tag, place, facing, its command
/// under way and how many wait, its ambient state, whether it has a conversation.
fn creatures(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let near = float3(param(&params, "near"));
    let radius = param(&params, "radius").and_then(Value::as_f64).map(|r| r as f32);
    let mut placed = world.query::<(&ScriptObject, Option<&Dialog>)>();
    let listed: Vec<(u32, Option<String>)> = placed.iter(world).map(|(o, d)| (o.0, d.map(|d| d.0.clone()))).collect();
    let script = &world.resource::<ScriptWorld>().0;
    let mut out = Vec::new();
    for (id, dialog) in listed {
        let Some(o) = script.get(id) else { continue };
        if let (Some(c), Some(r)) = (near, radius)
            && (0..2).map(|i| (o.position[i] - c[i]).powi(2)).sum::<f32>() > r * r
        {
            continue;
        }
        out.push(json!({
            "id": id,
            "tag": o.tag,
            "position": o.position,
            "facing": o.facing,
            "active": o.active,
            "script": o.script,
            "command": o.current.as_ref().map(|c| json!({ "kind": c.kind, "ints": c.ints, "floats": c.floats })),
            "queued": o.commands.len(),
            "ambient": o.locals.ints.get("AMBIENT_SYSTEM_STATE"),
            "conversation": dialog,
        }));
    }
    Ok(json!({ "creatures": out }))
}

/// Gives a creature a command, as a script's AddCommand: `move` or `jump` to `to` (game x, y),
/// `turn` to `facing`, `play` an `animation` (`loops`), `wait` `seconds`, `attack` the creature
/// tagged `target` (S5: one swing, as CommandAttack); `clear` first if asked.
fn command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("command wants a tag"))?;
    let object = object_of(world, tag)?;
    let kind = param(&params, "kind").and_then(Value::as_str).unwrap_or("");
    let num = |name: &str| param(&params, name).and_then(Value::as_f64);
    // S5: the attack's target, by its tag.
    let target = match (kind, param(&params, "target").and_then(Value::as_str)) {
        ("attack", Some(t)) => Some(object_of(world, t)?),
        ("attack", None) => return Err(bad("attack wants a target (a tag)")),
        _ => None,
    };
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    let area = script.get(object).map_or(0, |o| o.area);
    let place = || {
        float3(param(&params, "to")).map(|p| Location {
            area,
            position: p,
            facing: 0.0,
        })
    };
    let c = match kind {
        "move" | "jump" => CommandData {
            kind: if kind == "move" {
                paragon_script::MOVE_TO_LOCATION
            } else {
                paragon_script::JUMP_TO_LOCATION
            },
            ints: vec![0, 0],
            location: Some(place().ok_or_else(|| bad("move and jump want `to`: [x, y]"))?),
            ..CommandData::default()
        },
        "turn" => CommandData {
            kind: paragon_script::TURN,
            floats: vec![num("facing").unwrap_or(0.0) as f32],
            ..CommandData::default()
        },
        "play" => CommandData {
            kind: paragon_script::PLAY_ANIMATION,
            ints: vec![
                num("animation").unwrap_or(1.0) as i32,
                num("loops").unwrap_or(1.0) as i32,
                0,
                1,
            ],
            ..CommandData::default()
        },
        "wait" => CommandData {
            kind: paragon_script::WAIT,
            floats: vec![num("seconds").unwrap_or(1.0) as f32],
            ..CommandData::default()
        },
        // S5: CommandAttack(target, bForced 0).
        "attack" => CommandData {
            kind: paragon_script::ATTACK,
            ints: vec![0],
            objects: target.into_iter().collect(),
            ..CommandData::default()
        },
        other => {
            return Err(bad(format!(
                "no command kind {other:?}: move, jump, turn, play, wait, attack"
            )));
        }
    };
    if param(&params, "clear").and_then(Value::as_bool).unwrap_or(false)
        && let Some(o) = script.get_mut(object)
    {
        o.commands.clear();
    }
    script.add_command(object, c);
    Ok(json!({ "object": object }))
}

/// Sends an object an event of a type (its ints and objects as given), delivered this frame.
fn event(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    let mut e = paragon_script::EventData::new(kind as i32);
    e.target = object;
    e.creator = script.hero();
    e.ints = ints;
    let at = script.now;
    script.queue(paragon_script::Queued {
        at,
        event: e,
        script: None,
    });
    Ok(json!({ "object": object }))
}

/// Opens a creature's conversation (its own, or `file`).
fn talk(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("talk wants a tag"))?;
    let object = object_of(world, tag)?;
    let file = match param(&params, "file").and_then(Value::as_str) {
        Some(f) => f.to_owned(),
        None => {
            let mut dialogs = world.query::<(&ScriptObject, &Dialog)>();
            dialogs
                .iter(world)
                .find(|(o, _)| o.0 == object)
                .map(|(_, d)| d.0.clone())
                .ok_or_else(|| bad(format!("{tag} has no conversation")))?
        }
    };
    world.write_message(StartConversation {
        owner: object,
        tag: tag.to_owned(),
        file,
    });
    Ok(json!({ "owner": object }))
}

/// The conversation playing: who speaks, the line, and the replies offered (numbered from 1).
fn dialogue(In(_): In<Option<Value>>, world: &mut World) -> BrpResult {
    world.resource_scope(|world, mut talks: Mut<Talks>| {
        let view = world.resource::<Dialogue>().view(&mut talks);
        Ok(match view {
            Some((speaker, line, replies)) => json!({ "speaker": speaker, "line": line, "replies": replies }),
            None => Value::Null,
        })
    })
}

/// Chooses reply `reply` (from 1), or with none goes on past a line that offers no reply.
fn choose(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let reply = param(&params, "reply").and_then(Value::as_u64).map(|r| r as usize);
    if !world.resource::<Dialogue>().is_playing() {
        return Err(bad("no conversation is playing"));
    }
    world.resource_mut::<DialogueInput>().0 = Some(reply.map_or(0, |r| r.max(1)));
    Ok(json!({ "chosen": reply }))
}

/// Pauses or goes on (the virtual clock: scripts, commands and animation stop with it).
fn pause(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let paused = param(&params, "paused").and_then(Value::as_bool).unwrap_or(true);
    let mut time = world.resource_mut::<Time<Virtual>>();
    if paused {
        time.pause();
    } else {
        time.unpause();
    }
    Ok(json!({ "paused": paused }))
}

/// The script trace since `after` (a line's number): events delivered and commands begun and ended.
fn trace(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let after = param(&params, "after").and_then(Value::as_u64).unwrap_or(0);
    let trace = world.resource::<ScriptTrace>();
    let lines: Vec<Value> = trace
        .since(after)
        .map(|(n, line)| json!({ "n": n, "line": line }))
        .collect();
    Ok(json!({ "lines": lines, "last": trace.last() }))
}
