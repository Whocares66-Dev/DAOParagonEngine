//! A running Paragon driven from outside (issue #16): the Bevy Remote Protocol's JSON-RPC server
//! with Paragon's own methods, `paragon/*`, shaped like Eluvian's tools where they meet so that a
//! comparison with the game is the same calls against both. Built with the `remote` feature and
//! listening only when PARAGON_REMOTE is set (its value the port, else 15702), on 127.0.0.1.
//! tools/paragon_mcp.py makes them MCP tools.
//!
//! Positions are the game's (x, y, z with z up), as the scripts and Eluvian give them; facings
//! the game's degrees.

use crate::conversation::dialogue::{Dialogue, DialogueInput, StartConversation, Talks};
use crate::scripting::{ScriptObject, ScriptTrace, ScriptWorld};
use crate::vector::ToCore;
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::prelude::*;
use bevy::remote::{BrpError, BrpResult, RemotePlugin, http::RemoteHttpPlugin};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use paragon_core::game::commands::{CommandData, Location};
use paragon_core::{gui::GameMode, scripting::functions::NO_PERM_DEATH_CLEAR};
use serde_json::{Value, json};

pub struct ParagonRemotePlugin;

impl Plugin for ParagonRemotePlugin {
    fn build(&self, app: &mut App) {
        let Ok(port) = std::env::var("PARAGON_REMOTE") else {
            return;
        };
        let port = port.trim().parse().unwrap_or(bevy::remote::http::DEFAULT_PORT);
        info!("remote control on 127.0.0.1:{port}");
        let remote = RemotePlugin::default()
            .with_method_main("paragon/status", status)
            .with_method_main("paragon/quit", quit)
            .with_method_main("paragon/travel", travel)
            .with_method_main("paragon/spawn", spawn)
            .with_method_main("paragon/select", select)
            .with_method_main("paragon/record", record)
            .with_method_main("paragon/screenshot", screenshot)
            .with_method_main("paragon/camera", camera)
            .with_method_main("paragon/creatures", creatures)
            .with_method_main("paragon/pick", pick)
            .with_method_main("paragon/command", command)
            .with_method_main("paragon/event", event)
            .with_method_main("paragon/run", run)
            .with_method_main("paragon/script", script_command)
            .with_method_main("paragon/talk", talk)
            .with_method_main("paragon/dialogue", dialogue)
            .with_method_main("paragon/choose", choose)
            .with_method_main("paragon/pause", pause)
            .with_method_main("paragon/cutscene", cutscene)
            .with_method_main("paragon/movie", movie)
            .with_method_main("paragon/trace", trace)
            .with_method_main("paragon/stamps", stamps)
            // #86: the JSON lines of PARAGON_LOG_JSON, filtered, each whole.
            .with_method_main("paragon/log", log_lines)
            .with_method_main("paragon/chargen", chargen)
            .with_method_main("paragon/object", object)
            .with_method_main("paragon/snapshot", snapshot)
            .with_method_main("paragon/use", use_placeable)
            // sf-valor: debug switches for driving a fight past what a test needs to see.
            .with_method_main("paragon/setposition", set_position)
            .with_method_main("paragon/immortal", immortal)
            .with_method_main("paragon/sight", sight)
            .with_method_main("paragon/effect", effect)
            .with_method_main("paragon/plot", plot)
            // #112: the world map's pins read, or one set active or not (as SetWorldMapLocationStatus does).
            .with_method_main("paragon/pin", pin)
            .with_method_main("paragon/tutorials", tutorials)
            // The loot panel's buttons: Take All and the single takes.
            .with_method_main("paragon/loot", loot)
            // sf-objects: a creature property set, for testing.
            .with_method_main("paragon/property", property)
            // #34: the party's selection, control, hold and follow, and the player's move order.
            .with_method_main("paragon/party", party)
            .with_method_main("paragon/follower", follower)
            // The tactics screen's rows as the script world keeps them (paragon_core::game::combat::tactics::tactics_of), for a test.
            .with_method_main("paragon/tactics", tactics)
            // Issue #20: a saved game of the original loaded: character, kind and number as the game lists them.
            .with_method_main("paragon/load", load)
            .with_method_main("paragon/save", save)
            .with_method_main("paragon/give", give)
            // The gift screen's give: an item of the party's backpack to a follower (paragon_core::game::party::gift_item).
            .with_method_main("paragon/gift", gift)
            // #154: a store's state, and a trade with it as the store screen makes one.
            .with_method_main("paragon/store", store)
            // An item equipped as the inventory screen equips it (equip_item_gui), for a test or a driver.
            .with_method_main("paragon/equip", equip)
            .with_method_main("paragon/use_item", use_item)
            // A creature's quick bars with each slot's item copies and its CanUseAbility answer (#196 gaps).
            .with_method_main("paragon/quickbar", quickbar)
            .with_method_main("paragon/levelup", levelup)
            // The player's keys, mouse and wheel, through the window's own input (remote_input.rs).
            .with_method_main("paragon/input", crate::remote_input::input);
        // The game's interface movies (the `gui` feature): a pointer, buttons and the wheel, for a test.
        #[cfg(feature = "gui")]
        let remote = remote.with_method_main("paragon/gui", gui);
        app.add_plugins((remote, RemoteHttpPlugin::default().with_port(port)))
            .init_resource::<Recording>()
            .init_resource::<crate::remote_input::PendingInput>()
            .add_systems(First, crate::remote_input::drain_input)
            .add_systems(Last, record_frames);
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
    crate::coords::to_bevy(Vec3::from(p))
}

fn game_space(v: Vec3) -> [f32; 3] {
    crate::coords::to_game(v).to_array()
}

/// The object of a tag, in the world.
fn object_of(world: &World, tag: &str) -> Result<u32, BrpError> {
    // `#<id>` names an object by its id, `#module` the module (which has no tag): for an event to it.
    if let Some(rest) = tag.strip_prefix('#') {
        let script = &world.resource::<ScriptWorld>().0;
        return match rest {
            "module" => Ok(script.module()),
            _ => rest.parse::<u32>().map_err(|_| bad(format!("no object {tag}"))),
        };
    }
    world
        .resource::<ScriptWorld>()
        .0
        .by_tag(tag, 0)
        .ok_or_else(|| bad(format!("no object tagged {tag}")))
}

/// The frame, the time, whether paused, the area, whether a conversation plays and the game mode.
fn status(In(_): In<Option<Value>>, world: &mut World) -> BrpResult {
    Ok(status_of(world, false))
}

/// What `paragon/status` answers; `loading` while an area load holds the main thread (#207, [`LoadGate`]).
fn status_of(world: &World, loading: bool) -> Value {
    let time = world.resource::<Time<Virtual>>();
    let (elapsed, paused) = (time.elapsed_secs_f64(), time.is_paused());
    let area = world
        .resource::<crate::world::level::AreaToShow>()
        .0
        .as_ref()
        .map(|a| a.tag.clone());
    let talking = world.resource::<Dialogue>().is_playing();
    // sf-creatures: the scripts' game mode (GM_*: 2 GM_DEAD once the party is dead).
    let mode = world.resource::<ScriptWorld>().0.interface.game_mode as i32;
    // A conversation's participants, whose update stops (World.frozen).
    let mut frozen: Vec<u32> = world.resource::<ScriptWorld>().0.frozen.iter().copied().collect();
    frozen.sort_unstable();
    let held = world
        .get_resource::<crate::conversation::dialogue::RepliesHeld>()
        .is_some_and(|h| h.0);
    let cutscene = cutscene_status(world.resource::<crate::conversation::cutscene::Cutscenes>(), held);
    json!({ "seconds": elapsed, "paused": paused, "area": area, "conversation": talking, "gameMode": mode,
        "frozen": frozen, "cutscene": cutscene, "loading": loading, "interfaceHidden": interface_hidden(world) })
}

/// Whether the interface key has the main interface down (the tree's `interface_hidden`: `DragonAgeGUISystem::HandleMessage`
/// 0x00606720 flips +0x1F8 on `ToggleMainInterfaceMessage`), so a driver that wants the frame alone (tools/paragon_mcp.py's
/// paragon_compare, #84) knows whether to press it; None without the game's interface.
#[cfg(feature = "gui")]
fn interface_hidden(world: &World) -> Option<bool> {
    world
        .get_resource::<crate::ui::gui::SharedTree>()
        .and_then(|tree| tree.0.lock().ok().map(|t| t.interface_hidden))
}

#[cfg(not(feature = "gui"))]
fn interface_hidden(_: &World) -> Option<bool> {
    None
}

/// The remote control answering while an area load holds the main thread (#207: a status took over 20 s, and a quit sent
/// then was lost). Bevy's server hands each request to the main world's mailbox, which is read once a frame; while a load
/// runs (a transition, a save loaded) a thread of the gate's reads it instead: `paragon/status` is answered with the
/// state as the load began and `loading` true, `paragon/quit` is answered and the app quits once the load returns, and
/// every other request is put back in the mailbox for the frame after the load, in the order it came.
pub struct LoadGate {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<(Vec<bevy::remote::BrpMessage>, bool)>>,
    sender: async_channel::Sender<bevy::remote::BrpMessage>,
}

impl LoadGate {
    /// Opens the gate, when the remote control runs.
    pub fn open(world: &World) -> Option<Self> {
        let receiver = (**world.get_resource::<bevy::remote::BrpReceiver>()?).clone();
        let sender = (**world.get_resource::<bevy::remote::BrpSender>()?).clone();
        let answer = status_of(world, true);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("remote during a load".into())
            .spawn(move || {
                let (mut held, mut quit) = (Vec::new(), false);
                while !stopped.load(std::sync::atomic::Ordering::Acquire) {
                    let Ok(message) = receiver.try_recv() else {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        continue;
                    };
                    match message.method.as_str() {
                        "paragon/status" => {
                            let _ = message.sender.force_send(Ok(answer.clone()));
                        }
                        "paragon/quit" => {
                            quit = true;
                            let _ = message
                                .sender
                                .force_send(Ok(json!({ "quitting": true, "loading": true })));
                        }
                        _ => held.push(message),
                    }
                }
                (held, quit)
            })
            .ok()?;
        Some(Self {
            stop,
            thread: Some(thread),
            sender,
        })
    }

    /// Closes the gate: the requests held go back to the mailbox, and a quit asked meanwhile is made.
    pub fn close(mut self, world: &mut World) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        let Some(Ok((held, quit))) = self.thread.take().map(std::thread::JoinHandle::join) else {
            return;
        };
        for message in held {
            if let Err(e) = self.sender.force_send(message) {
                let _ = e
                    .into_inner()
                    .sender
                    .force_send(Err(bad("the mailbox was closed during a load")));
            }
        }
        if quit {
            world.write_message(AppExit::Success);
        }
    }
}

/// A saved game of the original loaded (issue #20): `save` as `<character>/<slot>` (`Hero/Slot_4`), or `character`,
/// `kind` (manual, auto, quick) and `number` as Eluvian's game_saves lists them.
fn load(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let name = match param(&params, "save").and_then(Value::as_str) {
        Some(save) => save.to_owned(),
        None => {
            let character = param(&params, "character")
                .and_then(Value::as_str)
                .ok_or_else(|| bad("load wants a save, or a character, kind and number"))?;
            let number = param(&params, "number").and_then(Value::as_i64).unwrap_or(1);
            // The engine's save kinds (manual 0, auto 1, quick 2), named as their folders are (`SaveGame::SlotPrefix`).
            let kind = match param(&params, "kind").and_then(Value::as_str).unwrap_or("manual") {
                "auto" => 1,
                "quick" => 2,
                _ => 0,
            };
            let prefix = paragon_core::gui::panels::saves::slot_prefix(kind);
            format!("{character}/{prefix}{number}")
        }
    };
    let gate = LoadGate::open(world);
    let area = crate::save::savegame::load_game(world, &name).map_err(bad);
    if let Some(gate) = gate {
        gate.close(world);
    }
    let area = area?;
    // As the load screen's load: the screens let go, the front end the game's (#159).
    #[cfg(feature = "gui")]
    crate::ui::saves::into_game(world);
    Ok(json!({ "loaded": name, "area": area }))
}

/// The running game saved. By default as Paragon's own (issue #20): `name` of a file in Paragon's saves folder
/// (PARAGON_SAVES, else `%LOCALAPPDATA%\Paragon\saves`), loaded again with `paragon/load` of `paragon:<name>`. With
/// `format` "original", as a saved game of the original in the profile: laid over the file of `base`
/// (`<character>/<slot>`; the game loaded from by default), into a new slot of that character (`slot`, a name that
/// does not exist; else the next `Slot_<n>`), named `name` on the load screen. Never over a slot that exists. The
/// result lists what the writer could not write and the ids it holds twice.
fn save(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    // As the game saves, in the loading mode under the Saving scene (saving.rs): `quick` as the quicksave key does.
    if param(&params, "kind").and_then(Value::as_str) == Some("quick") {
        let asked = if param(&params, "ignore_save_gate").and_then(Value::as_bool) == Some(true) {
            crate::save::saving::quicksave_ignoring_gate(world)
        } else {
            crate::save::saving::quicksave(world)
        };
        return Ok(
            json!({ "asked": "quick", "taken": asked, "busy": world.resource::<crate::save::saving::Saving>().busy() }),
        );
    }
    // `kind` "manual" (`slot`, default 1, and `name`) or "auto": as the save screen and DoAutoSave ask, in the loading mode.
    if let Some(kind @ ("manual" | "auto")) = param(&params, "kind").and_then(Value::as_str) {
        let name = param(&params, "name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let slot = param(&params, "slot").and_then(Value::as_i64).unwrap_or(1) as i32;
        let character = {
            let w = &world.resource::<ScriptWorld>().0;
            w.get(w.hero())
                .map(|h| h.strings.get("name").cloned().unwrap_or_else(|| h.tag.clone()))
                .unwrap_or_default()
        };
        // The manual save's message carries its slot; the autosave's is the proxy's (+0x7C), given here.
        let manual = kind == "manual";
        let kind_number = if manual {
            paragon_core::game_modes::screens::SAVE_KIND_MANUAL
        } else {
            paragon_core::game_modes::screens::SAVE_KIND_AUTO
        };
        let file_of = |slot: i32| {
            if manual {
                paragon_core::gui::panels::saves::stem(slot)
            } else {
                paragon_core::gui::panels::saves::autosave_name(&character, slot as u32)
            }
        };
        let file = file_of(slot);
        // As the game's handler does (0x006D1C60), a save its gate refuses is not taken (and said so here); `ignore_save_gate`
        // takes it anyway, for tests of a state the game never offers a save in.
        let taken = if param(&params, "ignore_save_gate").and_then(Value::as_bool) == Some(true) {
            let what = crate::save::saving::SaveAsk {
                kind: kind_number,
                file: file.clone(),
                name,
            };
            crate::save::saving::ask_ignoring_gate(world, what)
        } else if manual {
            crate::save::saving::ask(world, kind_number, slot, -1, file_of, name)
        } else {
            crate::save::saving::ask(world, kind_number, -1, slot, file_of, name)
        };
        return Ok(json!({
            "asked": kind, "file": file, "taken": taken,
            "busy": world.resource::<crate::save::saving::Saving>().busy()
        }));
    }
    let name = param(&params, "name")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("save wants a name"))?
        .to_owned();
    if param(&params, "format").and_then(Value::as_str) == Some("original") {
        let base = param(&params, "base").and_then(Value::as_str);
        let slot = param(&params, "slot").and_then(Value::as_str);
        let made = crate::save::savewrite::save_original(
            world,
            base,
            slot,
            &name,
            param(&params, "blank").and_then(Value::as_bool).unwrap_or(false),
        )
        .map_err(bad)?;
        let w = &made.written;
        return Ok(json!({
            "saved": name, "format": "original", "character": made.character, "slot": made.slot,
            "load": format!("{}/{}", made.character, made.slot),
            "folder": made.folder.display().to_string(), "path": made.das.display().to_string(), "bytes": made.bytes,
            "created": w.created, "removed": w.removed, "renumbered": w.renumbered,
            "unwritten": w.unwritten, "report": w.report, "duplicateIds": w.duplicate_ids,
        }));
    }
    let path = crate::save::capture::save_game(world, &name).map_err(bad)?;
    Ok(
        json!({ "saved": name, "path": path.display().to_string(), "bytes": std::fs::metadata(&path).map_or(0, |m| m.len()) }),
    )
}

/// What the cursor's pick answers at `cursor` [x, y] in window pixels from the camera as placed, or along a ray given
/// as `origin` and `direction` in the game's axes (controls.rs
/// `cursor_pick`): `kind` object, ground or nothing, with the object's `id`, `tag` and `type` or the ground's `walkable`, and the `hits` the pick walked.
/// The camera's transform takes a frame to settle after `paragon/camera`.
fn pick(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let from = match (float3(param(&params, "origin")), float3(param(&params, "direction"))) {
        (Some(origin), Some(direction)) => {
            let direction = Dir3::new(bevy_space(direction)).map_err(|_| bad("pick's direction is not a direction"))?;
            crate::input::controls::PickFrom::Ray(Ray3d::new(bevy_space(origin), direction))
        }
        _ => {
            let c = float3(param(&params, "cursor")).ok_or_else(|| bad("pick wants a cursor [x, y]"))?;
            crate::input::controls::PickFrom::Cursor(Vec2::new(c[0], c[1]))
        }
    };
    let (kind, id, walkable, hits) = crate::input::controls::pick_at(world, from).map_err(bad)?;
    let object = id.and_then(|id| {
        world
            .resource::<ScriptWorld>()
            .0
            .get(id)
            .map(|o| (o.tag.clone(), o.kind as i32))
    });
    Ok(
        json!({ "kind": kind, "id": id, "tag": object.as_ref().map(|o| o.0.clone()),
        "type": object.map(|o| o.1), "walkable": walkable, "hits": hits }),
    )
}

/// Quits, as closing the window does.
fn quit(In(_): In<Option<Value>>, world: &mut World) -> BrpResult {
    world.write_message(AppExit::Success);
    Ok(json!({ "quitting": true }))
}

/// An object made in the area shown, bare (no template read: CreateObject's own work), for trying
/// what draws objects made after an area's load: `template` (a .utc or .utp name), `placeable`
/// true for a placeable, `at` [x, y, z] in the game's axes (the hero's place by default).
fn spawn(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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
                f.create_object(kind, &template, l, "", true, NO_PERM_DEATH_CLEAR) // CALL 0x00687830 at 0x00669705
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
            o.state.insert("group", g as i32);
            paragon_core::game::combat::perception::cache_hostility(script, id);
        }
    }
    Ok(json!({ "object": id }))
}

/// Selects a creature, as a left click on it does (hud.rs): by `id`, or `tag`; none with neither.
fn select(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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
fn travel(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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
        if let Some(strref) = paragon_core::gui::functions::set_load_hint(&data, table as i32, hint as i32) {
            script.0.interface.load_hint = Some(strref);
        }
    }
    script.0.area_transition = Some((area.to_owned(), waypoint.to_owned()));
    Ok(json!({ "area": area, "waypoint": waypoint }))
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

/// Frames being saved for a video: where, how many a second, until when, and how many so far.
#[derive(Resource, Default)]
struct Recording {
    prefix: String,
    every: f64,
    next: f64,
    until: f64,
    count: u32,
}

/// Saves the window's frames for `seconds` (default 10) at `fps` (default 15) as `<prefix>NNNNN.png`,
/// for making a video of (ffmpeg); the frames are written a frame or two after they are taken.
fn record(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let prefix = param(&params, "prefix")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("record wants a prefix"))?
        .to_owned();
    let fps = param(&params, "fps").and_then(Value::as_f64).unwrap_or(15.0).max(1.0);
    let seconds = param(&params, "seconds").and_then(Value::as_f64).unwrap_or(10.0);
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    *world.resource_mut::<Recording>() = Recording {
        prefix: prefix.clone(),
        every: 1.0 / fps,
        next: now,
        until: now + seconds,
        count: 0,
    };
    Ok(json!({ "prefix": prefix, "fps": fps, "seconds": seconds }))
}

fn record_frames(mut commands: Commands, time: Res<Time<Real>>, mut recording: ResMut<Recording>) {
    let now = time.elapsed_secs_f64();
    if recording.prefix.is_empty() || now < recording.next {
        return;
    }
    if now > recording.until {
        info!("recorded {} frames as {}", recording.count, recording.prefix);
        recording.prefix.clear();
        return;
    }
    let path = format!("{}{:05}.png", recording.prefix, recording.count);
    commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    recording.count += 1;
    recording.next += recording.every;
}

/// Reads the camera, or with `position` and `target` (game coordinates) places it.
fn camera(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    // With yaw, pitch (degrees) or zoom (the controller's setting, -1 tactical to 1 close, as Eluvian's camera zoom), the game's camera is set and
    // drives the camera; with a position and target, the camera is placed and the game's let go.
    if ["yaw", "pitch", "zoom"].iter().any(|k| param(&params, k).is_some()) {
        let degrees = |k: &str| param(&params, k).and_then(Value::as_f64).map(|v| v as f32);
        world.resource_mut::<crate::camera::GameCamera>().set_view(
            degrees("yaw").map(f32::to_radians),
            degrees("pitch").map(f32::to_radians),
            degrees("zoom"),
        );
        return Ok(json!({ "game": true }));
    }
    if param(&params, "position").is_some() {
        world.resource_mut::<crate::camera::GameCamera>().set_on(false);
    }
    let mut cameras = world.query_filtered::<
        (&mut Transform, &mut Projection, Option<&mut FreeCameraState>),
        With<crate::render::render_path::PathCamera>,
    >();
    let Some((mut at, mut projection, state)) = cameras.iter_mut(world).next() else {
        return Err(bad("no camera"));
    };
    // The vertical field of view, in degrees: as given, else where a position is given PARAGON_FOV or
    // the game's 60, so a placed camera never keeps the explore or a cut's camera's (#84).
    let fov = param(&params, "fov")
        .and_then(Value::as_f64)
        .map(|f| f as f32)
        .or_else(|| {
            param(&params, "position").is_some().then(|| {
                std::env::var("PARAGON_FOV")
                    .ok()
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(60.0)
            })
        });
    if let (Some(fov), Projection::Perspective(p)) = (fov, projection.as_mut()) {
        p.fov = fov.to_radians();
    }
    let fov_now = match projection.as_ref() {
        Projection::Perspective(p) => Some(p.fov.to_degrees()),
        _ => None,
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
        "fov": fov_now,
    }))
}

/// A facing as Eluvian reads it, `GetFacing`'s default (bMirrorYAxis TRUE, 0x00655090): the script facing, 180 minus the
/// engine angle `Object::facing` holds (0 along +y, as `Vector::ToAngle` 0x004EE570 gives it), in (-180, 180]; the
/// object keeps the engine angle and a script's `GetFacing` mirrors it itself (DAOLib dev/script_commands/posorient.md).
fn script_facing(engine: f32) -> f32 {
    paragon_core::game::commands::mirror_facing(engine)
}

/// Every creature of the script world placed in the area: id, tag, place, facing, its command
/// under way and how many wait, its ambient state, whether it has a conversation.
fn creatures(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let near = float3(param(&params, "near"));
    let radius = param(&params, "radius").and_then(Value::as_f64).map(|r| r as f32);
    let mut placed = world.query::<(&ScriptObject, Option<&crate::world::level::Walker>)>();
    let listed: Vec<(u32, Option<f32>)> = placed.iter(world).map(|(o, w)| (o.0, w.map(|w| w.speed))).collect();
    let script = &world.resource::<ScriptWorld>().0;
    let ground = world.get_resource::<crate::movement::ground::Ground>().cloned();
    let rooms = world.resource::<crate::world::rooms::RoomVisibility>();
    let mut out = Vec::new();
    for (id, speed) in listed {
        let Some(o) = script.get(id) else { continue };
        let dialog = paragon_core::conversation::conversation_resref(script, id);
        // Its room and that room's seen state (0 never, 1 in view, 2 seen before) and darkness, as Eluvian's creatures
        // tool gives them (rooms.rs); `shown` is false for one the room visibility culls.
        let room = ground.as_ref().and_then(|g| g.room_of(script, id));
        let seen = room.and_then(|r| rooms.state_of(r));
        if let (Some(c), Some(r)) = (near, radius)
            && o.position
                .xy()
                .distance_squared(paragon_core::math::Vec2::new(c[0], c[1]))
                > r * r
        {
            continue;
        }
        out.push(json!({
            "id": id,
            "tag": o.tag,
            "position": o.position.to_array(),
            "facing": script_facing(o.facing()),
            "active": o.active,
            "script": o.script,
            "command": o.current.as_ref().map(|c| json!({ "kind": c.kind, "ints": c.ints, "floats": c.floats, "objects": c.objects })),
            "queued": o.commands.len(),
            "ambient": o.locals.ints.get("AMBIENT_SYSTEM_STATE"),
            "room": room,
            "seen": seen,
            "dark": room.map(|r| rooms.dark_of(r)),
            "shown": paragon_core::world::creature::shown_in_its_room(script, rooms, id),
            "conversation": dialog,
            // The walker's speed, which the walk cycle is rated from (the controller's, `MovementAnimController` [+0x134]).
            "speed": speed,
        }));
    }
    Ok(json!({ "creatures": out }))
}

/// Gives a creature a command, as a script's AddCommand: `move` or `jump` to `to` (game x, y),
/// `turn` to `facing`, `play` an `animation` (`loops`), `wait` `seconds`, `attack` the creature
/// tagged `target` (S5: one swing, as CommandAttack), `sheathe` or draw the weapons, `wait`, use `ability` (an abi_base ID) at the
/// creature tagged `target`, or at the ground `to` (S5: CommandUseAbility); `targetId` names the
/// target by its id where several share a tag; `clear` first if asked.
fn command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("command wants a tag"))?;
    let object = object_of(world, tag)?;
    let kind = param(&params, "kind").and_then(Value::as_str).unwrap_or("");
    let num = |name: &str| param(&params, name).and_then(Value::as_f64);
    // S5: the attack's target, by its id or its tag.
    let by_id = param(&params, "targetId").and_then(Value::as_u64).map(|id| id as u32);
    let target = match (kind, param(&params, "target").and_then(Value::as_str)) {
        ("attack" | "ability" | "deathblow", _) if by_id.is_some() => by_id,
        ("attack" | "deathblow", Some(t)) => Some(object_of(world, t)?),
        ("attack", None) => return Err(bad("attack wants a target (a tag)")),
        ("ability" | "talk" | "use" | "interact", Some(t)) => Some(object_of(world, t)?),
        _ => None,
    };
    // A use as a click gives it carries the action the placeable's state offers (`interact::use_object`: a stair or door
    // transitions only with its AREA_TRANSITION action, a bare 0 runs placeable_core's use and nothing comes of it); `action`
    // says another.
    let use_action = (kind == "use" && param(&params, "action").is_none())
        .then(|| {
            let install = world.resource::<crate::world::level::Install>().0.clone();
            let o = target?;
            let script = &world.resource::<ScriptWorld>().0;
            script
                .get(o)
                .map(|o| crate::world::interact::placeable_action_of(&install, o, 0))
        })
        .flatten();
    let grid = world.get_resource::<crate::movement::walk::Grid>().map(|g| g.0.clone());
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    // The controlled creature's player move is the click's: the party's group move (0x00764020, 0x006389F0), which also
    // plans the follow at once and swaps the formation's sides for a point behind the leader (`group_move`), as Eluvian's
    // `order` move does in the game (the followers' first orders come about 1.0 s after it) and `paragon/party` `order`
    // does here. A bare queued command skips that, and the followers then move into the leader's way (#341).
    if kind == "move"
        && param(&params, "player")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| paragon_core::game::party::controlled(script) == object)
        && paragon_core::game::party::controlled(script) == object
        && let Some(to) = float3(param(&params, "to"))
    {
        if param(&params, "clear").and_then(Value::as_bool).unwrap_or(false) {
            script.clear_all_commands(object);
        }
        let run = param(&params, "run")
            .and_then(Value::as_bool)
            .unwrap_or(script.party_state.run);
        let ground = |spot: paragon_core::math::Vec3, toward: paragon_core::math::Vec3| {
            crate::movement::follow::free_toward(grid.as_ref()?, spot, toward)
        };
        let z = script.get(object).map_or(0.0, |o| o.position.z);
        with_orders(world, |f| {
            paragon_core::game::party::follow::group_move(f, Vec3::new(to[0], to[1], z).core(), run, Some(&ground))
        });
        return Ok(json!({ "object": object }));
    }
    let area = script.get(object).map_or(0, |o| o.area);
    let place = || {
        float3(param(&params, "to")).map(|p| Location {
            area,
            position: paragon_core::math::Vec3::from_array(p),
            facing: 0.0,
            orientation: None,
        })
    };
    let c = match kind {
        "move" | "jump" => {
            let to = place().ok_or_else(|| bad("move and jump want `to`: [x, y]"))?;
            // A move of the creature the player controls is the player's order, as the click's and Eluvian's `order` move
            // (flag 6, PARTY.md "Orders to the selected"): run or walked as the party's run/walk toggle says (on, as the
            // game's party runs until told to walk). Any other creature's move is a script's AddCommand
            // (CommandMoveToLocation, bRun 0: a walk). `player` and `run` say otherwise.
            let player = kind == "move"
                && param(&params, "player")
                    .and_then(Value::as_bool)
                    .unwrap_or_else(|| paragon_core::game::party::controlled(script) == object);
            let run = kind == "move"
                && param(&params, "run")
                    .and_then(Value::as_bool)
                    .unwrap_or(player && script.party_state.run);
            let mut c = CommandData {
                kind: if kind == "move" {
                    paragon_core::game::commands::MOVE_TO_LOCATION
                } else {
                    paragon_core::game::commands::JUMP_TO_LOCATION
                },
                ints: vec![run.into(), 0],
                location: Some(to),
                ..CommandData::default()
            };
            if kind == "move" {
                c.set_flag(paragon_core::game::commands::FLAG_RUN, run);
                // A click's move: flag 6 its argument and the command the player's (MoveToLocation, CALL 0x006AE08B).
                c.set_flag(paragon_core::game::commands::FLAG_PLAYER, player);
                c.player_issued = player;
            }
            c
        }
        // A conversation started as CommandStartConversation starts one: its walk, then the
        // dialogue event to the target (`dialog` names a file, else the target's own).
        "talk" => CommandData {
            kind: paragon_core::game::commands::START_CONVERSATION,
            objects: vec![target.ok_or_else(|| bad("talk wants a target (a tag)"))?],
            strings: vec![
                param(&params, "dialog")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            ],
            ..CommandData::default()
        },
        // A use of an object as CommandUseObject gives one (the click's order, interact.rs): its walk to the use spot,
        // then EVENT_TYPE_USE; `action` the placeable action asked (the one the placeable's state offers by default, as a click's).
        "use" => CommandData {
            kind: paragon_core::game::commands::USE_OBJECT,
            ints: vec![num("action").map_or(use_action.unwrap_or(0), |a| a as i32)],
            objects: vec![target.ok_or_else(|| bad("use wants a target (a tag or #id)"))?],
            ..CommandData::default()
        },
        // InteractWithObject's command on this creature (the initiator): `animation` the interaction's row, `loops`, pose 1 with
        // its exit, and `player` to skip the reposition.
        "interact" => CommandData {
            kind: paragon_core::game::commands::INTERACT,
            ints: vec![
                num("animation").unwrap_or(0.0) as i32,
                1,
                num("loops").unwrap_or(0.0) as i32,
            ],
            objects: target.into_iter().collect(),
            flags: vec![
                false,
                param(&params, "player").and_then(Value::as_bool).unwrap_or(false),
                true,
                false,
                true,
            ],
            ..CommandData::default()
        },
        "turn" => paragon_core::game::commands::command_turn(num("facing").unwrap_or(0.0) as f32),
        "play" => CommandData {
            kind: paragon_core::game::commands::PLAY_ANIMATION,
            ints: vec![
                num("animation").unwrap_or(1.0) as i32,
                num("loops").unwrap_or(1.0) as i32,
                0,
                1,
            ],
            ..CommandData::default()
        },
        // Sheathing (sub-action 48): `draw` 1 draws, 0 sheathes, 2 toggles; `delay` the milliseconds before.
        "sheathe" => CommandData {
            kind: paragon_core::game::commands::SHEATHING,
            ints: vec![num("draw").unwrap_or(1.0) as i32, num("delay").unwrap_or(0.0) as i32],
            ..CommandData::default()
        },
        "wait" => CommandData {
            kind: paragon_core::game::commands::WAIT,
            floats: vec![num("seconds").unwrap_or(1.0) as f32],
            ..CommandData::default()
        },
        // S5: CommandAttack(target, bForced 0).
        "attack" => CommandData {
            kind: paragon_core::game::commands::ATTACK,
            ints: vec![0],
            objects: target.into_iter().collect(),
            ..CommandData::default()
        },
        // A deathblow as the scripts queue it: the attack's result 4 set (SetAttackResult), then CommandDeathBlow(target, 0).
        "deathblow" => {
            let t = target.ok_or_else(|| bad("deathblow wants a target (a tag)"))?;
            if let Some(o) = script.get_mut(object) {
                o.creature.attack.hands[0] = paragon_core::game::combat::attack::Hand {
                    result: paragon_core::game::combat::attack::RESULT_DEATHBLOW,
                    target: t,
                    effect: 0,
                };
            }
            CommandData {
                kind: paragon_core::game::commands::DEATHBLOW,
                ints: vec![0],
                objects: vec![t],
                ..CommandData::default()
            }
        }
        // S5: CommandUseAbility(ability, target, the ground point, conjure time -1, no item).
        "ability" => {
            let ability = num("ability").ok_or_else(|| bad("ability wants an ability (an abi_base ID)"))? as i32;
            let point = float3(param(&params, "to")).unwrap_or_default();
            if target.is_none() && float3(param(&params, "to")).is_none() {
                return Err(bad("ability wants a target (a tag) or `to`: [x, y]"));
            }
            // A selected creature's is the player's order, as the quickbar's (`Orders::UseAbility` 0x007F6690 →
            // `CCObject::QueuePlayerCommand` 0x0073D060: QueueNewCommand(25, ..., front 0, static 0, player issued 1,
            // override -1), so after commands.gda's add behaviour (QueueCommand 0x0073CD10: row 25, AddBehavior 2,
            // AddBehaviorSelf 1) at the back of the queue (`queue_player_command`), which raises PLAYER_COMMAND_ADDED
            // (94) and its order line; any other creature's is a script's CommandUseAbility. `player` says otherwise.
            let player = param(&params, "player")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| paragon_core::game::party::selection(script).contains(&object));
            let mut c = CommandData {
                kind: paragon_core::game::commands::USE_ABILITY,
                ints: vec![ability],
                floats: vec![-1.0],
                location: Some(paragon_core::game::commands::Location {
                    position: paragon_core::math::Vec3::from_array(point),
                    ..Default::default()
                }),
                objects: vec![target.unwrap_or(paragon_core::scripting::value::OBJECT_INVALID)],
                strings: vec![String::new()],
                ..CommandData::default()
            };
            c.player_issued = player;
            c
        }
        other => {
            return Err(bad(format!(
                "no command kind {other:?}: move, jump, turn, play, wait, sheathe, attack, ability"
            )));
        }
    };
    if param(&params, "clear").and_then(Value::as_bool).unwrap_or(false) {
        script.clear_all_commands(object);
    }
    if c.kind == paragon_core::game::commands::USE_ABILITY && c.player_issued {
        // The player's order, QueueCommand's modal check at once inside it (`queue_player_order`).
        let install = world.resource::<crate::world::level::Install>().0.clone();
        world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
            world.resource_scope(|world, talks: Mut<Talks>| {
                let mut script = world.resource_mut::<ScriptWorld>();
                crate::scripting::queue_player_order(&mut script, &install, &mut cache, Some(&talks), object, c);
            });
        });
    } else {
        script.add_command(object, c);
    }
    Ok(json!({ "object": object }))
}

/// The player's orders as a click gives them (`input::controls::order_functions`): their events at once on the scripts,
/// commands.gda's add behaviours read.
fn with_orders<T>(
    world: &mut World,
    call: impl FnOnce(&mut paragon_core::scripting::functions::Functions<'_>) -> T,
) -> T {
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            crate::input::controls::order_functions(&mut script, &install, &mut cache, Some(&talks), call)
        })
    })
}

/// #34: the party as the engine keeps it, after what is asked: `control` (a tag or an id) selects
/// a member as a click does (control to it, ON_SELECT), `add` adds one to the selection (Shift),
/// `all` toggles select all, `hold` sets HoldPositions, `run` the party's run/walk toggle,
/// `follow` {tag, on} sets a follower's follow flag, `ai` {tag, on} its party AI, `order` [x, y]
/// gives the player's move order to the selection (the click's), and `attack` (a tag or an id)
/// sends every selected creature at it (the click's attack). Answers the selection, the controlled creature, the leader and
/// each member's slot, place, command and whether the controlled creature perceives it.
fn party(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let who = |world: &World, v: &Value| -> Result<u32, BrpError> {
        match v {
            Value::Number(n) => n.as_u64().map(|n| n as u32).ok_or_else(|| bad("an id")),
            Value::String(t) => object_of(world, t),
            _ => Err(bad("a tag or an id")),
        }
    };
    let control = param(&params, "control").map(|v| who(world, v)).transpose()?;
    let add = param(&params, "add").map(|v| who(world, v)).transpose()?;
    let switch = |name: &str| -> Result<Option<(u32, bool)>, BrpError> {
        let Some(v) = param(&params, name) else { return Ok(None) };
        let tag = v.get("tag").ok_or_else(|| bad(format!("{name} wants a tag")))?;
        let on = v.get("on").and_then(Value::as_bool).unwrap_or(true);
        Ok(Some((who(world, tag)?, on)))
    };
    let follow = switch("follow")?;
    let ai = switch("ai")?;
    let order = float3(param(&params, "order"));
    let attack = param(&params, "attack").map(|v| who(world, v)).transpose()?;
    let grid = world.get_resource::<crate::movement::walk::Grid>().map(|g| g.0.clone());
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    if let Some(o) = control {
        paragon_core::game::party::select(
            &mut paragon_core::scripting::functions::Functions::new(script),
            o,
            false,
        );
    }
    if let Some(o) = add {
        paragon_core::game::party::select(&mut paragon_core::scripting::functions::Functions::new(script), o, true);
    }
    if param(&params, "all").and_then(Value::as_bool).unwrap_or(false) {
        paragon_core::game::party::select_all(script);
    }
    if let Some(hold) = param(&params, "hold").and_then(Value::as_bool) {
        script.party_state.hold = hold;
    }
    if let Some(run) = param(&params, "run").and_then(Value::as_bool) {
        script.party_state.run = run;
    }
    if let Some((o, on)) = follow
        && let Some(c) = script.get_mut(o)
    {
        c.state.insert("follow_party_leader", on.into());
    }
    if let Some((o, on)) = ai {
        paragon_core::game::party::set_party_ai(script, o, on);
    }
    if let Some(point) = order {
        // What each mover was doing is hard-cleared by its new move's add behaviour (issue_move, commands.gda row 20).
        let z = script
            .get(paragon_core::game::party::controlled(script))
            .map_or(0.0, |o| o.position.z);
        let ground = |spot: paragon_core::math::Vec3, toward: paragon_core::math::Vec3| {
            crate::movement::follow::free_toward(grid.as_ref()?, spot, toward)
        };
        // The click's group move runs whatever the toggle (`move_click`, 0x00764122).
        with_orders(world, |f| {
            paragon_core::game::party::follow::move_click(f, Vec3::new(point[0], point[1], z).core(), Some(&ground))
        });
    }
    if let Some(target) = attack {
        // The click's attack (`PerformActionOnTarget` 0x00712830, case 4), the core's one model of it.
        with_orders(world, |f| {
            paragon_core::gui::explore_actions::perform_action_on_target(
                f,
                target,
                paragon_core::gui::explore_actions::KIND_ATTACK,
                false,
            )
        });
    }
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    let controlled = paragon_core::game::party::controlled(script);
    let perceived = script
        .get(controlled)
        .map(|o| o.creature.perceived.clone())
        .unwrap_or_default();
    let mut members = paragon_core::game::party::members_in_order(script);
    let outside: Vec<u32> = script
        .party_state
        .non_party
        .iter()
        .copied()
        .filter(|m| !members.contains(m))
        .collect();
    members.extend(outside);
    let members: Vec<Value> = members
        .into_iter()
        .filter_map(|m| {
            let o = script.get(m)?;
            Some(json!({
                "id": m,
                "tag": o.tag,
                "slot": (m != controlled).then(|| paragon_core::game::party::follow::slot_of(script, m, controlled)).flatten(),
                "position": o.position.to_array(),
                "facing": script_facing(o.facing()),
                "command": o.current.as_ref().map(|c| json!({ "kind": c.kind, "ints": c.ints,
                    "to": c.location.map(|l| l.position.to_array()), "player": c.player_issued })),
                "queued": o.commands.len(),
                "perceived": perceived.contains(&m),
                "follow": o.state.get("follow_party_leader"),
                "aiLevel": o.state.get("ai_level"),
            }))
        })
        .collect();
    Ok(json!({
        "selection": paragon_core::game::party::selection(script),
        "controlled": controlled,
        "leader": paragon_core::game::party::leader(script),
        "hold": script.party_state.hold,
        "run": script.party_state.run,
        "swapped": script.party_state.follow.swapped,
        "moving": script.party_state.motion.get(&controlled).map(|m| m.destination.to_array()),
        "members": members,
    }))
}

/// SetFollowerState on a creature (`tag` or `id`, `state` 1 active, 2 available, 0 out): a party for testing.
fn follower(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let id = match (
        param(&params, "id").and_then(Value::as_u64),
        param(&params, "tag").and_then(Value::as_str),
    ) {
        (Some(id), _) => id as u32,
        (None, Some(tag)) => object_of(world, tag)?,
        (None, None) => return Err(bad("follower wants a tag or an id")),
    };
    let state = param(&params, "state").and_then(Value::as_i64).unwrap_or(1) as i32;
    paragon_core::game::party::set_follower_state(&mut world.resource_mut::<ScriptWorld>().0, id, state);
    Ok(json!({ "object": id, "state": state }))
}

/// A party member's tactics (`tag` or `id`) as the script world keeps them, the store its GetTactic* read: the switch,
/// the preset and each row (counted from 1, as the scripts count them).
fn tactics(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let id = match (
        param(&params, "id").and_then(Value::as_u64),
        param(&params, "tag").and_then(Value::as_str),
    ) {
        (Some(id), _) => id as u32,
        (None, Some(tag)) => object_of(world, tag)?,
        (None, None) => return Err(bad("tactics wants a tag or an id")),
    };
    let Some(t) = paragon_core::game::combat::tactics::tactics_of(&world.resource::<ScriptWorld>().0, id) else {
        return Ok(json!({ "object": id, "tactics": null }));
    };
    let rows: Vec<Value> = t
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            json!({ "index": i + 1, "enabled": e.enabled, "target": e.target_type, "condition": e.condition,
                "command": e.command, "param": e.param, "targetObject": e.target_object,
                "conditionObject": e.condition_object, "itemTag": e.item_tag })
        })
        .collect();
    Ok(
        json!({ "object": id, "enabled": t.enabled, "dirty": t.dirty, "presetType": t.preset_type,
        "presetIndex": t.preset_index, "presets": t.presets, "rows": rows }),
    )
}

/// Gives the item `item` (an id from the party's backpack) to the follower `tag` (or `id`), as the gift screen does
/// (GiftItemMessage: EVENT_TYPE_GIFT_ITEM to the follower; the scripts reckon the approval, move the item and destroy it).
/// The answer: the follower's approval before, and the pending approval notices; read the approval after a frame.
fn gift(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let follower = match (
        param(&params, "id").and_then(Value::as_u64),
        param(&params, "tag").and_then(Value::as_str),
    ) {
        (Some(id), _) => id as u32,
        (None, Some(tag)) => object_of(world, tag)?,
        (None, None) => return Err(bad("gift wants a follower tag or id")),
    };
    let item = param(&params, "item")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("gift wants an item id"))? as u32;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            if script.0.get(item).is_none() {
                return Err(bad("no such item"));
            }
            let before = paragon_core::game::party::for_script_get_follower_approval(&script.0, follower); // 0x006341C0
            // GiftItemMessage's handler (0x00718210), as the screen's message runs it; its DeliverNow CALL is 0x007182A6.
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                paragon_core::game::party::gift_item(f, follower, item) // the handler's work, 0x007182A6
            });
            Ok(json!({ "follower": follower, "item": item, "approval_before": before }))
        })
    })
}

/// Makes `count` items of the template `item` in the inventory of `tag`, for a loot panel to show.
fn give(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("give wants a tag"))?;
    let item = param(&params, "item")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("give wants an item template"))?
        .to_owned();
    let count = param(&params, "count").and_then(Value::as_i64).unwrap_or(1) as i32;
    let object = object_of(world, tag)?;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            let made = crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                paragon_core::game::items::loot::create_items_in(f, object, &item, count)
            });
            Ok(json!({ "object": object, "item": made }))
        })
    })
}

/// A store (`tag`, as `store_camp_bodahn`) as the trade sees it, after what is asked of it, in this order: `markup` and
/// `markdown` set (SetStoreMarkUp, SetStoreMarkDown), `sell` (an item id the party holds) sold to it, `buy` (an item id
/// of its stock) bought from it, `count` of each (1), as the store screen's SellItemMessage and BuyItemMessage (store.rs): a sale
/// is `Store::SellItem` as `HandleMessage_SellItemMessage` calls it (CALL 0x007EC839).
/// The answer: the store's values, its stock (id, template, stack, infinite), the party's purse and each trade's price
/// or why it was refused.
fn store(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("store wants a tag"))?;
    let store = object_of(world, tag)?;
    let id = |name: &str| param(&params, name).and_then(Value::as_u64).map(|v| v as u32);
    let (sell, buy) = (id("sell"), id("buy"));
    let count = param(&params, "count").and_then(Value::as_i64).unwrap_or(1) as i32;
    let mark = |name: &str| param(&params, name).and_then(Value::as_i64).map(|v| v as i32);
    let (markup, markdown) = (mark("markup"), mark("markdown"));
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let trades = world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                if let Some(d) = f.world.get_mut(store).and_then(|o| o.store.as_mut()) {
                    d.markup = markup.unwrap_or(d.markup);
                    d.markdown = markdown.unwrap_or(d.markdown);
                }
                let buyer = paragon_core::game::party::controlled(f.world);
                let sold = sell.map(|i| format!("{:?}", paragon_core::game::store::sell(f, store, buyer, i, count)));
                let bought = buy.map(|i| format!("{:?}", paragon_core::game::store::buy(f, store, buyer, i, count)));
                (sold, bought)
            })
        })
    });
    let script = &world.resource::<ScriptWorld>().0;
    let o = script.get(store).ok_or_else(|| bad("no such store"))?;
    let stock: Vec<Value> = o
        .inventory
        .iter()
        .filter_map(|i| {
            let item = script.get(*i)?;
            let data = item.item.as_ref()?;
            Some(json!([i, item.resref, data.stack, data.props.infinite]))
        })
        .collect();
    let d = o.store.clone().unwrap_or_default();
    Ok(json!({
        "store": store, "tag": o.tag, "template": o.resref,
        "markup": d.markup, "markdown": d.markdown, "gold": d.gold, "maxBuyPrice": d.max_buy_price,
        "willNotBuy": d.will_not_buy, "willOnlyBuy": d.will_only_buy,
        "items": stock.len(), "stock": stock,
        "purse": script.money(script.hero()),
        "sold": trades.0, "bought": trades.1,
    }))
}

/// Equips `item` (an object id held by the creature or its party) on the creature of `tag`, in `slot` (script.ldf's
/// INVENTORY_SLOT_*, the main hand's 0 by default), as the inventory screen does (`equip_item_gui`: EQUIP events and all).
fn equip(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("equip wants a tag"))?;
    let item = param(&params, "item")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("equip wants an item id"))? as u32;
    let slot = param(&params, "slot").and_then(Value::as_i64).unwrap_or(0) as i32;
    let object = object_of(world, tag)?;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            let equipped = crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                paragon_core::game::items::equip_item_gui(f, object, item, slot).done
            });
            Ok(json!({ "object": object, "item": item, "slot": slot, "equipped": equipped }))
        })
    })
}

/// Uses an item as the quickbar's click does (`spending::use_item`): `tag` the user, `item` the item's object id, `target`
/// a tag (the user itself by default), `ability` in place of the item's own. Answers the ability ordered, or why it was
/// refused (not an item, not carried, no ability, no stack, on cooldown, disabled, a target it may not take).
fn use_item(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("use_item wants a tag"))?;
    let item = param(&params, "item")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("use_item wants an item id"))? as u32;
    let caster = object_of(world, tag)?;
    let target = match param(&params, "target").and_then(Value::as_str) {
        Some(t) => Some(object_of(world, t)?),
        None => None,
    };
    let ability = param(&params, "ability").and_then(Value::as_i64).map(|a| a as i32);
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, talks: Mut<Talks>| {
        let mut cache = std::mem::take(&mut *world.resource_mut::<crate::scripting::ScriptCache>());
        let mut script = world.resource_mut::<ScriptWorld>();
        let used = crate::scripting::spending::use_item(
            &mut script,
            &install,
            &mut cache,
            Some(&talks),
            caster,
            item,
            target,
            ability,
            None,
        );
        *world.resource_mut::<crate::scripting::ScriptCache>() = cache;
        used.map(|ability| json!({ "object": caster, "item": item, "ability": ability }))
            .map_err(bad)
    })
}

/// A creature's quick bars (`tag`, else the controlled creature): the bar shown, the lock, and each slot's bar, number,
/// ability, item id (whether it still exists), its copies (tag and template), and on the bar shown whether it may be used
/// now with CanUseAbility's reason and its text (`paragon_core::gui::quickbar::quickslot_usable`). `set` {slot, ability, tag, learn} first puts
/// a slot as SetQuickslot does (`paragon_core::gui::quickbar::set_quickslot`, on the bar shown).
fn quickbar(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let o = match param(&params, "tag").and_then(Value::as_str) {
        Some(t) => object_of(world, t)?,
        None => paragon_core::game::party::controlled(&world.resource::<ScriptWorld>().0),
    };
    let conjuring = {
        let mut casts = world.query::<(&ScriptObject, &crate::scripting::abilities::Casting)>();
        casts
            .iter(world)
            .find(|(s, _)| s.0 == o)
            .and_then(|(_, c)| c.conjuring())
    };
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, talks: Mut<Talks>| {
        let mut cache = std::mem::take(&mut *world.resource_mut::<crate::scripting::ScriptCache>());
        let mut script = world.resource_mut::<ScriptWorld>();
        if let Some(set) = param(&params, "set") {
            let int = |k: &str| set.get(k).and_then(Value::as_i64).map(|v| v as i32);
            let tag = set.get("tag").and_then(Value::as_str).unwrap_or("");
            // `learn`: the creature is given the ability first, as AddAbility's insert does (a test's spell, #340; no
            // passive is synced, so not for a passive ability).
            if set.get("learn").and_then(Value::as_bool) == Some(true)
                && let (Some(ability), Some(c)) = (int("ability"), script.0.get_mut(o))
            {
                c.abilities.add_ability(ability);
            }
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                paragon_core::gui::quickbar::set_quickslot(
                    f,
                    o,
                    int("slot").unwrap_or(-1),
                    int("ability").unwrap_or(0),
                    tag,
                    set.get("template").and_then(Value::as_str).unwrap_or(""),
                );
            });
        }
        // CanUseAbility for each slot of the bar shown (it may run an item's restriction scripts).
        let shown: Vec<i32> = script.0.interface.quickbars.get(&o).map_or(Vec::new(), |bar| {
            bar.slots
                .keys()
                .filter(|(b, _)| *b == bar.current)
                .map(|&(_, n)| n)
                .collect()
        });
        let usable: std::collections::HashMap<i32, Result<(), Option<i32>>> =
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                shown
                    .into_iter()
                    .map(|n| (n, paragon_core::gui::quickbar::quickslot_usable(f, o, n, conjuring)))
                    .collect()
            });
        *world.resource_mut::<crate::scripting::ScriptCache>() = cache;
        let script = world.resource::<ScriptWorld>();
        let w = &script.0;
        let Some(bar) = w.interface.quickbars.get(&o) else {
            return Ok(json!({ "object": o, "bars": null }));
        };
        let mut keys: Vec<_> = bar.slots.keys().copied().collect();
        keys.sort_unstable();
        let slots: Vec<Value> = keys
            .into_iter()
            .map(|(b, n)| {
                let s = &bar.slots[&(b, n)];
                let copies = s.is_item().then_some(s);
                let mut v = json!({
                    "bar": b,
                    "slot": n,
                    "ability": s.ability,
                    "item": s.item,
                    "item_exists": w.get(s.item).is_some(),
                    "item_tag": copies.map(|c| c.tag.clone()),
                    "template": copies.map(|c| c.template.clone()),
                });
                if b == bar.current {
                    let usable = usable.get(&n).cloned().unwrap_or(Err(None));
                    let reason = usable.err().flatten();
                    v["usable"] = json!(usable.is_ok());
                    v["reason"] = json!(reason);
                    v["reason_text"] = json!(reason.and_then(|r| talks.string(r as u32)));
                }
                v
            })
            .collect();
        Ok(json!({ "object": o, "current": bar.current, "locked": bar.locked, "slots": slots }))
    })
}

/// Spends a creature's level-up points as the level-up screen's confirm does (`spending::level_up`): `tag`,
/// `attributes` [[attribute 1 to 6, points], ...], `abilities` [ids], `specializations` [ids]. With nothing to spend it
/// answers the points left. Refused whole, with the reason, where any pick is not allowed.
fn levelup(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("levelup wants a tag"))?;
    let creature = object_of(world, tag)?;
    let ids = |name: &str| -> Vec<i32> {
        param(&params, name)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_i64).map(|v| v as i32).collect())
            .unwrap_or_default()
    };
    let attributes: Vec<(i32, i32)> = param(&params, "attributes")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|pair| {
                    let pair = pair.as_array()?;
                    Some((pair.first()?.as_i64()? as i32, pair.get(1)?.as_i64()? as i32))
                })
                .collect()
        })
        .unwrap_or_default();
    let spend = paragon_core::gui::levelup::Spending {
        attributes,
        abilities: ids("abilities"),
        specializations: ids("specializations"),
    };
    let points = |p: paragon_core::gui::levelup::Points| json!({ "attribute": p.attribute, "skill": p.skill, "talent": p.talent, "specialization": p.specialization });
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            if spend.attributes.is_empty() && spend.abilities.is_empty() && spend.specializations.is_empty() {
                let left = crate::scripting::spending::level_up_points(
                    &mut script,
                    &install,
                    &mut cache,
                    Some(&talks),
                    creature,
                );
                return Ok(json!({ "object": creature, "points": points(left) }));
            }
            crate::scripting::spending::level_up(&mut script, &install, &mut cache, Some(&talks), creature, &spend)
                .map(|r| {
                    json!({
                        "object": creature,
                        "before": points(r.before),
                        "after": points(r.after),
                        "attributes": r.attributes,
                        "events": r.events,
                    })
                })
                .map_err(bad)
        })
    })
}

/// Sends an object an event of a type (its ints and objects as given), delivered this frame.
/// Runs a script of the install at once (`scripting::run_now`, as RunScript runs one), for a test of what a script command
/// asks of the host: `{script, tag?}`, the caller the object of that tag (`#module` by default).
fn run(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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
fn script_command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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
        .map(|w| paragon_core::game::party::controlled(&w.0))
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
        e.objects = list.iter().filter_map(Value::as_u64).map(|id| id as u32).collect();
    }
    e.ints = ints;
    let at = script.now + delay;
    script.queue(paragon_core::scripting::events::Queued {
        at,
        event: e,
        script: None,
    });
    Ok(json!({ "object": object }))
}

/// Opens a creature's conversation (its own, or `file`).
/// Nothing opens when no starting line's condition holds at the plot's state (Duncan's `bhm300_duncan`
/// holds none before the tower's escort, #110), and an ambient starting line is a bark, not a conversation.
/// With `line` the earlier lines' actions are not run, so what they would switch (the Fade's Mouse, whose
/// MOUSE_TURNS_HUMAN line makes `bhm600cr_mouse_human` the speaker, #109) is not: the speaker falls back to
/// the owner, as the engine's inactive-speaker rule has it.
fn talk(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("talk wants a tag"))?;
    let object = object_of(world, tag)?;
    let file = match param(&params, "file").and_then(Value::as_str) {
        Some(f) => f.to_owned(),
        None => paragon_core::conversation::conversation_resref(&world.resource::<ScriptWorld>().0, object)
            .map(str::to_owned)
            .ok_or_else(|| bad(format!("{tag} has no conversation")))?,
    };
    // With `line`, the conversation opens at that line, its conditions not asked.
    if let Some(at) = param(&params, "line").and_then(Value::as_u64) {
        world.resource_mut::<crate::conversation::dialogue::OpenAt>().0 = Some(at as u32);
    }
    world.write_message(StartConversation {
        owner: object,
        other: paragon_core::scripting::value::OBJECT_INVALID,
        tag: tag.to_owned(),
        file,
        forced: false,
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
    // The parameter is `reply`; a driver that sent another name (`index`, `choice`) got `chosen: null` and the line was
    // gone past as with no reply, so any other name is refused.
    if let Some(Value::Object(map)) = &params
        && let Some(other) = map.keys().find(|k| k.as_str() != "reply")
    {
        return Err(bad(format!(
            "unknown parameter `{other}`: the reply to choose is `reply`, from 1"
        )));
    }
    let reply = param(&params, "reply").and_then(Value::as_u64).map(|r| r as usize);
    if !world.resource::<Dialogue>().is_playing() {
        return Err(bad("no conversation is playing"));
    }
    // A reply is refused, not kept, unless the next update takes it as this line's (#258): while none is on offer (the line
    // still playing, its cut holding them) the game shows none to choose, and in the lockout after a continue was taken it
    // ignores a reply (0x0068D0A6). A choice answered as chosen and then dropped made a driver send it again, onto the next
    // line. Going on (no reply) is always taken.
    let held = world
        .get_resource::<crate::conversation::dialogue::RepliesHeld>()
        .is_some_and(|h| h.0);
    if reply.is_some() {
        let dialogue = world.resource::<Dialogue>();
        if !dialogue.offering(held) {
            return Err(bad("the line is still playing: no reply is offered yet"));
        }
        if !dialogue.accepts_reply(held) {
            return Err(bad(
                "a continue was just taken: no reply is taken until its lockout has run out (a second)",
            ));
        }
    }
    world.resource_mut::<DialogueInput>().0 = Some(reply.map_or(0, |r| r.max(1)));
    Ok(json!({ "chosen": reply }))
}

/// The cutscene playing: its name, time, run time, whether it is a line's and has ended. With
/// `name`, that cutscene is loaded as a script's LoadCutscene loads one (no replacements); with
/// `skip` true, it is skipped as Space skips it.
fn cutscene(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    if let Some(name) = param(&params, "name").and_then(Value::as_str) {
        let mut script = world.resource_mut::<ScriptWorld>();
        script.0.ask_cutscene(name.to_owned(), Vec::new());
        return Ok(json!({ "loading": name }));
    }
    let held = world
        .get_resource::<crate::conversation::dialogue::RepliesHeld>()
        .is_some_and(|h| h.0);
    let mut cutscenes = world.resource_mut::<crate::conversation::cutscene::Cutscenes>();
    if param(&params, "skip").and_then(Value::as_bool) == Some(true) {
        cutscenes.skip = true;
    }
    let mut status = cutscene_status(&cutscenes, held);
    // With `actors` true, each actor's place as of the time shown, and the camera's actor.
    if param(&params, "actors").and_then(Value::as_bool) == Some(true)
        && let Some(playing) = &cutscenes.playing
        && let Value::Object(map) = &mut status
    {
        let (places, camera) = playing.actor_places();
        let actors: Vec<Value> = places
            .into_iter()
            .map(|(name, object, at, yaw)| json!({ "name": name, "object": object, "position": at, "yaw": yaw }))
            .collect();
        map.insert("actors".into(), Value::Array(actors));
        map.insert("camera".into(), json!(camera));
    }
    Ok(status)
}

/// The movie playing (issue #94): its name, the seconds into it, its length and the queue behind it. With `name`, that
/// movie is played as the script command PlayMovie plays one; with `skip` true, it is skipped as Space skips it.
fn movie(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    if let Some(name) = param(&params, "name").and_then(Value::as_str) {
        let mut script = world.resource_mut::<ScriptWorld>();
        script.0.interface.movies.push(name.to_owned());
        // Filed as PlayMovie files it (ForScript_PlayMovie's `SetGameMode(10, 0)`, the CALL at 0x006DC6D0).
        script.0.interface.play_movie(); // CALL 0x006DC6D0, then +0x84 set (0x006DC713)
    }
    let mut movies = world.resource_mut::<crate::ui::video::Movies>();
    if param(&params, "skip").and_then(Value::as_bool) == Some(true) {
        movies.skip = true;
    }
    Ok(match movies.status() {
        Some((name, seconds, length, queued)) => {
            json!({ "name": name, "seconds": seconds, "length": length, "queued": queued })
        }
        None => json!({ "playing": false, "last": movies.last }),
    })
}

/// `held` is whether the line's cut holds the conversation's replies (`RepliesHeld`).
fn cutscene_status(cutscenes: &crate::conversation::cutscene::Cutscenes, held: bool) -> Value {
    match &cutscenes.playing {
        Some(p) => json!({ "name": p.name, "seconds": p.clock.t, "runTime": p.run_time(), "line": p.is_line_cut(),
            "ended": p.clock.ended, "holdingReplies": p.is_line_cut() && held }),
        None => Value::Null,
    }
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

/// Makes the hero as character creation does: `race` (1 dwarf, 2 elf, 3 human), `gender` (1 male, 2
/// female), `class` (1 warrior, 2 wizard, 3 rogue), `background` (1 Dalish, 2 commoner, 3 city, 4
/// magi, 5 noble), `name`, `soundSet`, `attributes` [[property, points], ...], `abilities` [id, ...].
/// Answers what the scripts logged and the hero after.
fn chargen(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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

/// An object in full: its tag, template, place, script, state, locals, properties, abilities and
/// effects, and the area transition asked for if any. By `tag`, `id`, or the hero with neither.
/// With `script`, its event script is set first (for trying a creature with another script), and
/// with `appearance` its appearance, with `at` its place.
fn object(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let id = match (
        param(&params, "tag").and_then(Value::as_str),
        param(&params, "id").and_then(Value::as_u64),
    ) {
        (Some(tag), _) => object_of(world, tag)?,
        (None, Some(id)) => id as u32,
        (None, None) => world.resource::<ScriptWorld>().0.hero(),
    };
    if let Some(script) = param(&params, "script").and_then(Value::as_str)
        && let Some(o) = world.resource_mut::<ScriptWorld>().0.get_mut(id)
    {
        o.script = script.to_owned();
    }
    // With `state` ({name: int}), those of its state are set first (combat_state, for trying a
    // creature's stance); only names the world already keeps.
    if let Some(Value::Object(states)) = param(&params, "state") {
        let mut script = world.resource_mut::<ScriptWorld>();
        if let Some(o) = script.0.get_mut(id) {
            for (name, value) in states {
                if let (Some(key), Some(v)) = (
                    o.state
                        .keys()
                        .find(|k| **k == name.as_str())
                        .copied()
                        .or_else(|| paragon_core::world::creature::state_key(name)),
                    value.as_i64(),
                ) {
                    o.state.insert(key, v as i32);
                }
            }
        }
    }
    // With `at` ([x, y, z], the game's), it is put there at once (for trying places, as the room visibility's).
    if let Some(at) = float3(param(&params, "at")) {
        let script = &mut world.resource_mut::<ScriptWorld>().0;
        if let Some(o) = script.get_mut(id) {
            o.position = paragon_core::math::Vec3::from_array(at);
            script.placed.push(id);
        }
    }
    // With `appearance`, its apr_base row is set first, as SetAppearanceType does (a shape taken).
    if let Some(appearance) = param(&params, "appearance").and_then(Value::as_i64)
        && let Some(o) = world.resource_mut::<ScriptWorld>().0.get_mut(id)
    {
        o.appearance = appearance as i32;
    }
    Ok(object_json(world, id))
}

fn object_json(world: &World, id: u32) -> Value {
    let script = &world.resource::<ScriptWorld>().0;
    let Some(o) = script.get(id) else {
        return Value::Null;
    };
    let mut properties: Vec<_> = o.properties.iter().map(|((p, k), v)| json!([p, k, v])).collect();
    properties.sort_by_key(|p| (p[0].as_i64(), p[1].as_i64()));
    let mut abilities: Vec<_> = o.abilities.iter().copied().collect();
    abilities.sort_unstable();
    json!({
        "id": id,
        "tag": o.tag,
        "template": o.resref,
        "area": o.area,
        "position": o.position.to_array(),
        "appearance": o.appearance,
        "active": o.active,
        "script": o.script,
        "state": o.state,
        "ints": o.locals.ints.iter().collect::<std::collections::BTreeMap<_, _>>(),
        "strings": o.locals.strings.iter().collect::<std::collections::BTreeMap<_, _>>(),
        "resources": o.locals.resources.iter().collect::<std::collections::BTreeMap<_, _>>(),
        "properties": properties,
        "abilities": abilities,
        // sf-objects: its perception list and modal abilities on (paragon-core's combat.rs).
        "perceived": o.creature.perceived,
        // Its threat table, [enemy, value] in the order the AI reads it (GetThreatEnemy, GetThreatValueByObjectID).
        "threat": o.creature.threat,
        "modal": o.creature.modal,
        // The command queue (kind, id) behind the current one, and whether the current one is finished.
        "queue": o.commands.iter().map(|c| json!([c.kind, c.id])).collect::<Vec<_>>(),
        "finished": script.finished(id),
        "effects": o.effects.len(),
        // Each effect's type and source ability, for looking at what the AI's conditions see.
        "effect_kinds": o.effects.iter().map(|e| json!([e.kind, e.ability])).collect::<Vec<_>>(),
        // Ability cooldowns running: [ability, item tag, seconds left].
        "cooldowns": o
            .creature
            .cooldowns
            .iter()
            .filter(|(_, c)| c.end > script.now)
            .map(|((a, tag), c)| json!([a, tag, c.end - script.now]))
            .collect::<Vec<_>>(),
        // The properties as GetCreatureProperty answers them: id -> [total, current] (current -1 where it has none).
        "totals": (1..=60)
            .map(|p| (
                p.to_string(),
                json!([paragon_core::world::properties::property(script, id, p, 1), paragon_core::world::properties::property(script, id, p, 3)]),
            ))
            .collect::<serde_json::Map<_, _>>(),
        // The same with each effect's duration type, length and seconds left (none while it has no end), for
        // comparing an effect's time with the game's (Eluvian's `creature` effects).
        "effect_list": o
            .effects
            .iter()
            .map(|e| json!({
                "kind": e.kind,
                "ability": e.ability,
                "creator": e.creator,
                "durationType": e.duration_type,
                "duration": e.duration,
                "remaining": e.ends.map(|t| (t - script.now).max(0.0)),
                // The visual effects row it shows while held (its EFFECT_INTEGER_VFX, 0x0079FC10), if any.
                "vfx": e.visual_row(),
            }))
            .collect::<Vec<_>>(),
        // Items (paragon-core's items.rs): equipped by slot, the backpack, each by id and
        // template; an item's own holder and stack.
        "equipped": o
            .equipped
            .iter()
            .map(|(slot, i)| (slot.to_string(), json!({ "id": i, "template": script.get(*i).map(|i| &i.resref) })))
            .collect::<serde_json::Map<_, _>>(),
        "weaponSets": o.weapon_sets.iter().map(|((set, slot), i)| json!([set, slot, i])).collect::<Vec<_>>(),
        // A member of the party pool's backpack is the party's (`World::pack_of`), its purse too.
        "inventory": script
            .backpack(o.id)
            .iter()
            .map(|i| json!({ "id": i, "template": script.get(*i).map(|i| &i.resref) }))
            .collect::<Vec<_>>(),
        "money": script.get(script.pack_of(o.id)).and_then(|p| p.state.get("money")).copied().unwrap_or(0),
        // The corpse decay (paragon-core's decay.rs): ms since death, whether the step ran, the fade alpha.
        "decay": json!({ "deadMs": o.creature.decay.dead_ms, "stepped": o.creature.decay.stepped, "fade": o.creature.decay.fade, "destroyAt": paragon_core::world::destroy::due_at(script, o.id), "totalMs": script.decay.total_ms, "limit": paragon_core::game::combat::decay::get_corpse_limit(script.interface.graphics_detail_level) }),
        "maxInventory": script.max_slots(o.id),
        "sharedInventory": script.pack_of(o.id) != o.id,
        "item": o.item.as_ref().map(|i| json!({ "owner": i.owner, "baseItem": i.base_item, "material": i.material, "stack": i.stack })),
        "areaTransition": script.area_transition,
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
/// creature of the hero's area, inactive ones too, keyed `tag|template#k`, k counting that tag and template in the order
/// they were made (the ids' order, as the game's). `plots` [name, ...] adds every named flag of each (a defined flag
/// answered by its plot's script, as GetPartyPlotFlag with nCallScript FALSE does); `vars` [{object, name, type}] adds
/// locals, the object module, area, hero, controlled, a creature's key or an id, the type int, float, string or
/// object; `file` writes it there as well. Not given: the events `cursor`, Paragon having no events bus.
fn snapshot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    use paragon_core::{scripting::value::OBJECT_INVALID, world::ObjectType};
    use std::collections::HashMap;
    let paused = world.resource::<Time<Virtual>>().is_paused();
    let frame = world.resource::<bevy::diagnostic::FrameCount>().0;
    // The plots first: a defined flag's read runs its script, which needs the world mutable.
    let plots = match param(&params, "plots") {
        None => None,
        Some(Value::Array(names)) => {
            let names: Vec<String> = names.iter().filter_map(Value::as_str).map(str::to_owned).collect();
            Some(snapshot_plots(world, &names)?)
        }
        Some(_) => return Err(bad(r#"snapshot: `plots` lists plots by name, like ["bed000pt_main"]"#)),
    };
    let script = &world.resource::<ScriptWorld>().0;
    let hero = script.hero();
    let area = script.get(hero).map_or(OBJECT_INVALID, |h| h.area);
    let mut creatures: Vec<&paragon_core::world::Object> = script
        .ids()
        .into_iter()
        .filter_map(|id| script.get(id))
        .filter(|o| o.kind == ObjectType::Creature && o.area == area)
        .collect();
    creatures.sort_unstable_by_key(|o| o.id);
    let mut counts: HashMap<(&str, &str), u32> = HashMap::new();
    let keys: HashMap<u32, String> = creatures
        .iter()
        .map(|o| {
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
        json!({ "current": paragon_core::world::properties::property(script, id, p, 3), "max": paragon_core::world::properties::property(script, id, p, 1) })
    };
    let mut listed = serde_json::Map::new();
    for o in &creatures {
        let key = &keys[&o.id];
        let effects: Vec<Value> = o
            .effects
            .iter()
            .map(|e| {
                json!({
                    "type": daolib_sys::effect_type_name(e.kind).map_or_else(|| json!(e.kind), |n| json!(n)),
                    "ability": (e.ability > 0).then_some(e.ability),
                    "remaining": e.ends.map(|t| (t - script.now).max(0.0)),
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
                "name": o.strings.get("name"),
                "position": { "x": o.position.x, "y": o.position.y, "z": o.position.z },
                // As Eluvian reads it, GetFacing's default (bMirrorYAxis TRUE): script facing, 180 minus the engine angle
                // that Object::facing holds, in (-180, 180] (DAOLib dev/script_commands/posorient.md, GetFacing).
                "facingDegrees": script_facing(o.facing()),
                // PROPERTY_DEPLETABLE_HEALTH 7 and PROPERTY_DEPLETABLE_MANA_STAMINA 8.
                "health": depletable(o.id, 7),
                "stamina": depletable(o.id, 8),
                "dead": script.is_dead(o.id),
                "active": o.is_active(),
                "group": o.state.get("group").copied().unwrap_or(-1),
                "combatState": o.state.get("combat_state").copied().unwrap_or(0),
                "attackTarget": o.creature.attack_target.map_or(Value::Null, key_of),
                "command": o.current.as_ref().map(|c| c.kind),
                "effects": effects,
            }),
        );
    }
    let party: Vec<Value> = paragon_core::game::party::members(script)
        .into_iter()
        .map(key_of)
        .collect();
    let (day, ms) = script.world_timer();
    let mut answer = json!({
        "schema": "eluvian/snapshot 1",
        "source": "paragon",
        "area": script.get(area).map(|a| a.tag.clone()),
        "mode": mode_name(script.interface.game_mode),
        "paused": paused,
        // The world timer a save writes and a load restores, in seconds: a day is DAY_MS.
        "gameTime": f64::from(day) * (paragon_core::world::DAY_MS / 1000) as f64 + f64::from(ms) / 1000.0,
        "worldTime": { "day": day, "ms": ms },
        "frame": frame,
        "creatures": listed,
        "party": party,
        "controlled": key_of(paragon_core::game::party::controlled(script)),
    });
    if let Some(plots) = plots {
        answer["plots"] = plots;
    }
    if let Some(asked) = param(&params, "vars") {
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
                "module" => script.module(),
                "area" => area,
                "hero" => hero,
                "controlled" => paragon_core::game::party::controlled(script),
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
            let locals = script.get(id).map(|o| &o.locals);
            let value = match kind {
                "int" => json!(locals.and_then(|l| l.ints.get(name)).copied().unwrap_or(0)),
                "float" => json!(locals.and_then(|l| l.floats.get(name)).copied().unwrap_or(0.0)),
                "string" => json!(locals.and_then(|l| l.strings.get(name)).cloned().unwrap_or_default()),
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
    if let Some(path) = param(&params, "file").and_then(Value::as_str) {
        let text = serde_json::to_string_pretty(&answer).map_err(|e| bad(e.to_string()))?;
        std::fs::write(path, text + "\n")
            .map_err(|e| bad(format!("snapshot: `file`: {path} cannot be written: {e}")))?;
        answer["file"] = json!(path);
    }
    Ok(answer)
}

/// The plots asked of a snapshot, {plot: {flag name: set}}: every flag the plot names, its stored flags as kept and its
/// defined ones as its script answers them (GetPartyPlotFlag with nCallScript FALSE, which Eluvian's snapshot calls).
fn snapshot_plots(world: &mut World, names: &[String]) -> Result<Value, BrpError> {
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let mut plots = serde_json::Map::new();
    for name in names {
        let plot =
            crate::scripting::plots::plot(&install, name).ok_or_else(|| bad(format!("snapshot: no plot {name}")))?;
        let flags: Vec<(String, i32)> = plot
            .flags
            .iter()
            .filter(|f| !f.name.is_empty() && f.id < 512)
            .map(|f| (f.name.clone(), f.id))
            .collect();
        let values = world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
            world.resource_scope(|world, talks: Mut<Talks>| {
                let mut script = world.resource_mut::<ScriptWorld>();
                let hero = script.0.hero();
                crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                    flags
                        .iter()
                        .map(|(flag, id)| (flag.clone(), json!(f.plot_flag(&plot.guid, *id, hero, false))))
                        .collect::<serde_json::Map<_, _>>()
                })
            })
        });
        plots.insert(name.clone(), Value::Object(values));
    }
    Ok(Value::Object(plots))
}

/// Uses a placeable (`tag`) as the hero would: EVENT_TYPE_USE to its script.
fn use_placeable(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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

/// sf-objects: sets a creature's property (properties.gda's row) of a value type (1 total, 2
/// base, 3 current, 4 modifier) as SetCreatureProperty would, for testing a fight's end: `tag`
/// or `id`, `property`, `kind`, `value`.
fn property(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let object = match param(&params, "id").and_then(Value::as_u64) {
        Some(id) => id as u32,
        None => object_of(
            world,
            param(&params, "tag")
                .and_then(Value::as_str)
                .ok_or_else(|| bad("property wants a tag or an id"))?,
        )?,
    };
    let int = |name: &str| param(&params, name).and_then(Value::as_i64).map(|v| v as i32);
    // `ability`: gives the creature that ability (an abi_base ID), for a test of the screens that list them.
    if let Some(ability) = int("ability") {
        if let Some(o) = world.resource_mut::<ScriptWorld>().0.get_mut(object) {
            o.abilities.add_ability(ability);
        }
        return Ok(json!({ "object": object, "ability": ability }));
    }
    let (Some(property), Some(kind)) = (int("property"), int("kind")) else {
        return Err(bad("property wants `property` and `kind`"));
    };
    let value = param(&params, "value")
        .and_then(Value::as_f64)
        .ok_or_else(|| bad("property wants a value"))? as f32;
    let mut script = world.resource_mut::<ScriptWorld>();
    if let Some(o) = script.0.get_mut(object) {
        o.properties.insert((property, kind), value);
    }
    Ok(json!({ "object": object }))
}

/// The most lines `paragon/log` answers with when `limit` is not given: a page a reader takes in at once.
const LOG_PAGE: u64 = 200;

/// Issue #86: the log's lines as PARAGON_LOG_JSON has them (log_json.rs), each whole: from line `since` (0, the first),
/// of `level` or more severe (error, warn, info, debug, trace), whose target begins with `target`, whose message holds
/// `contains` (without case), at most `limit`. Answers the lines and `next`, the `since` that goes on from them.
fn log_lines(In(params): In<Option<Value>>) -> BrpResult {
    let path = crate::log_json::path()
        .ok_or_else(|| bad("PARAGON_LOG_JSON names no file: the log is written as JSON lines only when it does"))?;
    let text = |name: &str| param(&params, name).and_then(Value::as_str).map(str::to_owned);
    let level = match text("level") {
        Some(level) => Some(level.parse().map_err(|_| bad(format!("no log level {level}")))?),
        None => None,
    };
    let query = crate::log_json::Query {
        since: param(&params, "since").and_then(Value::as_u64).unwrap_or(0) as usize,
        level,
        target: text("target"),
        contains: text("contains"),
        limit: param(&params, "limit").and_then(Value::as_u64).unwrap_or(LOG_PAGE) as usize,
    };
    let file = std::fs::File::open(&path).map_err(|e| bad(format!("{}: {e}", path.display())))?;
    let found = crate::log_json::query(std::io::BufReader::new(file), &query)
        .map_err(|e| bad(format!("{}: {e}", path.display())))?;
    Ok(json!({ "lines": found.lines, "next": found.next }))
}

/// Issue #130, debug: the creatures' stamps on the walk grid: how many, what the sync system has cost, and with `at` ([x, y],
/// the game's) the kinds and ring counters of the cells about it (rows from the north) and with `tag` that creature's stamp.
fn stamps(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let Some(grid) = world.get_resource::<crate::movement::walk::Grid>() else {
        return Err(bad("no walk grid"));
    };
    let grid = &grid.0;
    let mut out =
        json!({ "stamped": grid.stamped_creatures().count(), "cost": crate::movement::creature_stamps::cost() });
    if let Some(at) = param(&params, "at").and_then(Value::as_array) {
        let at = Vec2::new(
            at.first().and_then(Value::as_f64).unwrap_or(0.0) as f32,
            at.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32,
        );
        let (row, column) = grid.cell_of(at.core());
        let rows: Vec<String> = (-4..=4)
            .rev()
            .map(|dr| {
                (-4..=4)
                    .map(|dc| {
                        format!(
                            "{}{}",
                            grid.kind(row + dr, column + dc),
                            grid.ring_of(row + dr, column + dc)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        out["cells"] = json!(rows);
    }
    if let Some(tag) = param(&params, "tag").and_then(Value::as_str) {
        let object = object_of(world, tag)?;
        let grid = &world.resource::<crate::movement::walk::Grid>().0;
        out["stamp"] = grid.creature_stamp(object).map_or(
            Value::Null,
            |s| json!({ "at": [s.position.x, s.position.y], "soft": s.soft, "ghost": s.ghost, "ps": s.personal_space }),
        );
    }
    Ok(out)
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

/// Debug: what a ray between two points (`from`, `to`, game coordinates) meets under a mask (`mask`, the eye-to-eye 0x24 by
/// default) in the area's static physics and placeables: `clear`, or the hit's point, distance, mask bits, room and prop.
fn sight(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let from = float3(param(&params, "from")).ok_or_else(|| bad("sight wants from: [x, y, z]"))?;
    let to = float3(param(&params, "to")).ok_or_else(|| bad("sight wants to: [x, y, z]"))?;
    let mask = param(&params, "mask")
        .and_then(Value::as_u64)
        .map_or(crate::movement::ground::SIGHT_MASK, |m| m as u32);
    let ground = world
        .get_resource::<crate::movement::ground::Ground>()
        .cloned()
        .ok_or_else(|| bad("no collision in this area"))?;
    Ok(match ground.first_hit(from, to, mask) {
        None => json!({ "clear": true }),
        Some(h) => json!({
            "clear": false, "point": h.point, "distance": h.distance, "bits0": h.bits0, "room": h.room, "prop": h.prop,
        }),
    })
}

/// SetPosition's snap alone (issue #144, paragon-core's `placement.rs`): the creature `tag` put at `to` [x, y, z] as the
/// script command does with safe 0, so the jump's walk-grid pre-check (GetSafeLocation) is not in the way. Answers where it
/// landed.
fn set_position(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("setposition wants a tag"))?;
    let object = object_of(world, tag)?;
    let to = float3(param(&params, "to")).ok_or_else(|| bad("setposition wants `to`: [x, y, z]"))?;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let landed = world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                f.put_with_snap(object, paragon_core::math::Vec3::from_array(to))
            })
        })
    });
    Ok(json!({ "object": object, "position": landed.to_array() }))
}

/// sf-valor, debug: an object made immortal or not (its `Immortal`, as `SetImmortal` sets it:
/// the damage scripts keep its health from falling below 1).
fn immortal(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("immortal wants a tag"))?;
    let object = object_of(world, tag)?;
    let value = param(&params, "value").and_then(Value::as_bool).unwrap_or(true);
    // As Engine_SetImmortal sets it (0x006AD130: the flag +0x2C0 and, on a creature, its Health's minimum 1), so a
    // blow's damage keeps it at 1 health as the scripts' own SetImmortal does.
    paragon_core::world::creature::set_immortal(&mut world.resource_mut::<ScriptWorld>().0, object, value.into());
    Ok(json!({ "object": object, "immortal": value }))
}

/// Debug (#33): an effect of a type kept on a creature without its scripts, or taken off by its id, so that its pose (`effect_poses`)
/// can be looked at: `{tag, type}` answers the effect's id, `{tag, remove: id}` takes it off. The scripts' rules (a stun's penalties) are not run.
fn effect(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("effect wants a tag"))?;
    let at = param(&params, "at").and_then(Value::as_array).map(|a| {
        let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        [n(0), n(1), n(2)]
    });
    let mut object = object_of(world, tag)?;
    // With `at`, on the object's area at that place, as Engine_ApplyEffectAtLocation applies it.
    if at.is_some()
        && let Some(o) = world.resource::<ScriptWorld>().0.get(object)
    {
        object = o.area;
    }
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    if let Some(id) = param(&params, "remove").and_then(Value::as_i64) {
        if let Some(o) = script.get_mut(object) {
            o.effects.retain(|e| e.id != id as i32);
        }
        script.effect_poses.push((object, id as i32, false));
        return Ok(json!({ "object": object, "removed": id }));
    }
    let kind = param(&params, "type")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("effect wants a type (or remove)"))? as i32;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    let id = 900_000 + script.effect_poses.len() as i32 + script.get(object).map_or(0, |o| o.effects.len() as i32);
    // Its row's flags and animation as the effect's constructor copies them (effects.gda), so what it disables is disabled.
    let (flags, animation) = {
        use paragon_core::world::game::Data;
        let data = crate::scripting::install_data::InstallData::new(&install, None);
        let column = |c: &str| data.m2da_int(136, c, kind, "").unwrap_or(0);
        (column("Flags"), column("Animation"))
    };
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    let now = script.now;
    let row = param(&params, "row").and_then(Value::as_i64).map(|r| r as i32);
    let seconds = param(&params, "seconds").and_then(Value::as_f64).map(|s| s as f32);
    if let Some(o) = script.get_mut(object) {
        o.effects.push(paragon_core::game::effects::EffectData {
            id,
            kind,
            flags,
            animation,
            // With `row`, a visual effect of that row: permanent, or for `seconds`.
            ints: row.map(|r| vec![r]).unwrap_or_default(),
            vectors: at
                .map(|a| vec![paragon_core::math::Vec3::from_array(a)])
                .unwrap_or_default(),
            duration_type: if seconds.is_some() {
                paragon_core::game::effects::DURATION_TEMPORARY
            } else {
                0
            },
            duration: seconds.unwrap_or(0.0),
            ends: seconds.map(|s| now + f64::from(s)),
            ..paragon_core::game::effects::EffectData::default()
        });
    }
    script.effect_poses.push((object, id, true));
    Ok(json!({ "object": object, "effect": id }))
}

/// #112, debug: the primary map's pins as `{tag, area, status}`; with `pin` (a tag) and `status` (1 not active, 2 active) that pin's
/// status is set as SetWorldMapLocationStatus sets it (the flash suppressed).
fn pin(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    let wm = &script.interface.world_map;
    if let Some(tag) = param(&params, "pin").and_then(Value::as_str) {
        let status = param(&params, "status").and_then(Value::as_i64).unwrap_or(2) as i32;
        let id = wm
            .maps
            .values()
            .find_map(|m| {
                m.pins
                    .iter()
                    .copied()
                    .find(|p| wm.pins.get(p).is_some_and(|p| p.def.tag == tag))
            })
            .ok_or_else(|| bad(format!("no pin {tag}")))?;
        script.set_world_map_location_status(id, status, true);
    }
    let wm = &script.interface.world_map;
    let pins: Vec<Value> = wm
        .primary_pins()
        .map(|(_, p)| json!({ "tag": p.def.tag, "area": p.def.area, "status": p.status, "terrain": p.def.terrain }))
        .collect();
    let player = wm
        .maps
        .get(&wm.primary)
        .and_then(|m| wm.pins.get(&m.player))
        .map(|p| p.def.tag.clone());
    Ok(json!({ "pins": pins, "player": player }))
}

/// sf-valor, debug: a plot's flag read, or with `value` set as a conversation's action sets it (the
/// plot's script told first), the hero its owner: `{plot, flag, value?}`, the plot by name or GUID.
/// Answers the flag's value and whether it was set.
fn plot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let name = param(&params, "plot")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("plot wants a plot"))?
        .to_owned();
    let flag = param(&params, "flag")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("plot wants a flag"))? as i32;
    // With no `value` the flag is read (a defined flag asks its plot's script, as GetPlotFlag does); with one it
    // is set (paragon-agent-2, 2026-10-19: a call meant as a read used to set the flag).
    let value = param(&params, "value").and_then(Value::as_bool);
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let now = world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            let hero = script.0.hero();
            match value {
                Some(value) => {
                    crate::scripting::plots::set_plot_flag(
                        &mut script.0,
                        &install,
                        &mut cache,
                        Some(&talks),
                        &name,
                        flag,
                        value,
                        hero,
                    );
                    value
                }
                None => crate::scripting::plots::plot_flag(
                    &mut script.0,
                    &install,
                    &mut cache,
                    Some(&talks),
                    &name,
                    flag,
                    hero,
                ),
            }
        })
    });
    Ok(json!({ "plot": name, "flag": flag, "value": now, "set": value.is_some() }))
}

/// The tutorials' control (paragon-core's tutorials.rs), debug: `{consume?: "head" | "all"}` first takes the head or all
/// (`ConsumeTutorial`), then answers the pages waiting (title and text resolved), `enabled`, `paused` and `show`.
fn tutorials(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let consume = match param(&params, "consume").and_then(Value::as_str) {
        None => None,
        Some("head") => Some(paragon_core::gui::tutorials::Consume::Head),
        Some("all") => Some(paragon_core::gui::tutorials::Consume::All),
        Some(_) => return Err(bad("consume is head or all")),
    };
    // The interface's tutorial box consumes it; without the interface (no-default-features) there is no box to consume.
    #[cfg(feature = "gui")]
    if let Some(what) = consume {
        crate::ui::tutorials::consume_what(&mut world.resource_mut::<ScriptWorld>(), what);
    }
    #[cfg(not(feature = "gui"))]
    let _ = consume;
    let talks = world.resource::<Talks>();
    let text = |id: u32| talks.string(id).unwrap_or_default();
    let training = world.resource::<ScriptWorld>().0.interface.training_mode;
    let world_paused = world.resource::<ScriptWorld>().0.paused();
    let t = &world.resource::<ScriptWorld>().0.interface.tutorials;
    let entries: Vec<Value> = t
        .entries
        .iter()
        .map(|e| json!({ "title": text(e.title), "text": text(e.text), "codex": e.codex, "allowPausing": e.allow_pausing }))
        .collect();
    Ok(
        json!({ "entries": entries, "enabled": t.enabled, "paused": t.paused, "show": t.show, "trainingMode": training, "worldPaused": world_paused }),
    )
}

/// The loot panel's buttons (`paragon_core::game::items::loot::acquire_all_items`, `acquire_item`, `container_acquire_item`):
/// `{container, item?, into?}`, the container and the receiver `into` ("selected", the controlled creature, by
/// default, or a tag or id) as a tag or an id. With no `item`: Take All from the container into the receiver.
/// With one: that item (which the container, when given, must hold) taken into the receiver, or, where `into`
/// is a placeable, put into it (`Container.AcquireItem`). Answers the items moved and whether any failed (the
/// panel's `Inventory.FlashFullOverlay`).
fn loot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let who = |world: &World, v: &Value| -> Result<u32, BrpError> {
        match v {
            Value::Number(n) => n.as_u64().map(|n| n as u32).ok_or_else(|| bad("an id")),
            Value::String(t) => object_of(world, t),
            _ => Err(bad("a tag or an id")),
        }
    };
    let container = param(&params, "container").map(|v| who(world, v)).transpose()?;
    let item = param(&params, "item").map(|v| who(world, v)).transpose()?;
    let selected = param(&params, "into").and_then(Value::as_str) == Some("selected");
    let into = match param(&params, "into") {
        Some(v) if !selected => Some(who(world, v)?),
        _ => None,
    };
    let to_default = paragon_core::game::party::controlled(&world.resource::<ScriptWorld>().0);
    if into.is_none() && to_default == paragon_core::scripting::value::OBJECT_INVALID {
        return Err(bad("nobody is controlled, give `into`"));
    }
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            let to = into.unwrap_or(to_default);
            let placeable = script
                .0
                .get(to)
                .is_some_and(|o| o.kind == paragon_core::world::ObjectType::Placeable);
            // The tags before the take: a merged item is gone after it.
            let tags: std::collections::HashMap<u32, String> = container
                .into_iter()
                .filter_map(|c| script.0.get(c))
                .flat_map(|c| script.0.backpack(c.id).iter().copied())
                .chain(item)
                .filter_map(|i| Some((i, script.0.get(i)?.tag.clone())))
                .collect();
            let taken =
                crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                    match (container, item) {
                        (Some(c), None) => Ok(paragon_core::game::items::loot::acquire_all_items(f, to, c)),
                        (c, Some(i)) => {
                            if let Some(c) = c
                                && !f.world.backpack(c).contains(&i)
                            {
                                return Err(bad("the container does not hold that item"));
                            }
                            Ok(if placeable {
                                paragon_core::game::items::loot::container_acquire_item(f, to, i)
                            } else {
                                paragon_core::game::items::loot::acquire_item(f, to, i)
                            })
                        }
                        (None, None) => Err(bad("loot wants a container or an item")),
                    }
                })?;
            let moved: Vec<Value> = taken
                .moved
                .iter()
                .map(|&i| json!({ "id": i, "tag": tags.get(&i) }))
                .collect();
            Ok(json!({ "receiver": to, "moved": moved, "failed": taken.failed }))
        })
    })
}

/// The interface's pointer: `action` move, press, release or wheel at (`x`, `y`) in the window's pixels, with `button` (0 left,
/// 1 right, 2 middle) or the wheel's `amount` in notches.
#[cfg(feature = "gui")]
fn gui(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let number = |name: &str| param(&params, name).and_then(Value::as_f64);
    let action = param(&params, "action")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("gui wants an action"))?
        .to_owned();
    let (x, y) = (number("x").unwrap_or(0.0), number("y").unwrap_or(0.0));
    if action == "var" {
        let movie = param(&params, "movie").and_then(Value::as_str).unwrap_or("").to_owned();
        let path = param(&params, "path").and_then(Value::as_str).unwrap_or("").to_owned();
        return Ok(json!({ "value": crate::ui::gui::variable(world, &movie, &path) }));
    }
    if action == "probe" {
        world.resource_mut::<crate::ui::gui::GuiInput>().point(x, y);
        // The pointer is given to the movies on the next frame: the answer is of the one before. Ask again.
        let found: Vec<Value> = crate::ui::gui::probe(world)
            .into_iter()
            .map(|(movie, any, handler)| json!({ "movie": movie, "any": any, "handler": handler }))
            .collect();
        return Ok(json!({ "entities": found }));
    }
    if action == "set" {
        let movie = param(&params, "movie").and_then(Value::as_str).unwrap_or("").to_owned();
        let path = param(&params, "path").and_then(Value::as_str).unwrap_or("").to_owned();
        let value = match param(&params, "value") {
            Some(Value::Bool(b)) => paragon_gui::player::ExternalValue::Bool(*b),
            Some(Value::Number(n)) => paragon_gui::player::ExternalValue::Number(n.as_f64().unwrap_or(0.0)),
            Some(Value::String(t)) => paragon_gui::player::ExternalValue::String(t.clone()),
            _ => paragon_gui::player::ExternalValue::Undefined,
        };
        return Ok(json!({ "set": crate::ui::gui::set_variable(world, &movie, &path, value) }));
    }
    if action == "invoke" {
        let text = |name: &str| param(&params, name).and_then(Value::as_str).unwrap_or("").to_owned();
        let args: Vec<paragon_gui::player::ExternalValue> = param(&params, "args")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|v| match v {
                        Value::Bool(b) => paragon_gui::player::ExternalValue::Bool(*b),
                        Value::Number(n) => paragon_gui::player::ExternalValue::Number(n.as_f64().unwrap_or(0.0)),
                        Value::String(t) => paragon_gui::player::ExternalValue::String(t.clone()),
                        _ => paragon_gui::player::ExternalValue::Null,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let value = crate::ui::gui::invoke(world, &text("movie"), &text("object"), &text("method"), &args);
        return Ok(json!({ "value": value }));
    }
    if action == "send" {
        let text = param(&params, "text").and_then(Value::as_str).unwrap_or("").to_owned();
        crate::ui::gui::send(world, &text);
        return Ok(json!({ "ok": true }));
    }
    if action == "type" {
        let text = param(&params, "text").and_then(Value::as_str).unwrap_or("").to_owned();
        world.resource_mut::<crate::ui::gui::GuiInput>().type_text(&text);
        return Ok(json!({ "ok": true }));
    }
    world
        .resource_mut::<crate::ui::gui::GuiInput>()
        .push(
            &action,
            x,
            y,
            number("button").unwrap_or(0.0) as u8,
            number("amount").unwrap_or(1.0) as f32,
        )
        .map_err(bad)?;
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::script_facing;

    /// The report mirrors the engine angle as `GetFacing` does: a creature walking +y (engine angle 0) reads 180 and one
    /// walking -y (180) reads 0, as Eluvian's do; along x the two angles agree (#376).
    #[test]
    fn the_facing_reported_is_the_script_facing() {
        assert_eq!(script_facing(0.0).abs(), 180.0);
        assert_eq!(script_facing(180.0), 0.0);
        assert_eq!(script_facing(-90.0), -90.0);
        assert_eq!(script_facing(90.0), 90.0);
        assert!((script_facing(30.0) - 150.0).abs() < 1e-4);
    }

    /// The status says the main interface is up until the interface key takes it down, and down after (the constructor leaves
    /// +0x1F8 at 1, shown; 0x00606720 flips it on each press), for paragon_compare's picture without it (#84).
    #[cfg(feature = "gui")]
    #[test]
    fn the_status_says_whether_the_interface_key_has_the_interface_down() {
        use super::interface_hidden;
        let mut world = bevy::prelude::World::new();
        assert_eq!(interface_hidden(&world), None);
        let tree = crate::ui::gui::SharedTree::default();
        world.insert_resource(tree.clone());
        assert_eq!(interface_hidden(&world), Some(false));
        tree.0.lock().unwrap().toggle_main_interface();
        assert_eq!(interface_hidden(&world), Some(true));
        tree.0.lock().unwrap().toggle_main_interface();
        assert_eq!(interface_hidden(&world), Some(false));
    }
}
