//! A running Paragon driven from outside (issue #16): the Bevy Remote Protocol's JSON-RPC server
//! with Paragon's own methods, `paragon/*`, shaped like Eluvian's tools where they meet so that a
//! comparison with the game is the same calls against both. Built with the `remote` feature and
//! listening only when PARAGON_REMOTE is set (its value the port, else 15702), on 127.0.0.1.
//! tools/paragon_mcp.py makes them MCP tools.
//!
//! Positions are the game's (x, y, z with z up), as the scripts and Eluvian give them; facings
//! the game's degrees.

use crate::conversation::dialogue::talks::Talks;
use crate::remote::combat_party::{command, follower, party, tactics};
use crate::remote::debug::{effect, immortal, pin, plot, property, set_position, sight, stamps, tutorials};
use crate::remote::game_control::{
    campaign, event, pause, quit, run, script_command, select, spawn, travel, use_placeable,
};
#[cfg(feature = "gui")]
use crate::remote::gui_input::{chargen, chargen_options, gui};
use crate::remote::inspection::{
    area_objects, creatures, journal, log_lines, mod_tool, mod_tools, mods, object, snapshot, trace, watchdog,
};
use crate::remote::inventory::{equip, gift, give, levelup, loot, quickbar, store, use_item};
use crate::remote::save_load::{load, save};
use crate::remote::status::status;
use crate::remote::talk::{choose, cutscene, dialogue, movie, talk};
use crate::remote::view::{Recording, camera, pick, record, record_frames, screenshot};
use crate::scripting::{ScriptCache, rules};
use bevy::prelude::*;
use bevy::remote::http::RemoteHttpPlugin;
use bevy::remote::{BrpError, RemotePlugin};
use serde_json::Value;

mod combat_party;
mod debug;
mod game_control;
#[cfg(feature = "gui")]
mod gui_input;
mod input;
mod inspection;
mod inventory;
mod memory;
mod perf;
mod save_load;
pub(crate) mod status;
mod talk;
mod view;

pub struct ParagonRemotePlugin;

impl Plugin for ParagonRemotePlugin {
    fn build(&self, app: &mut App) {
        let Some(port) = crate::settings::Settings::in_world(app.world()).startup.remote_port else {
            return;
        };
        info!("remote control on 127.0.0.1:{port}");
        let remote = RemotePlugin::default()
            .with_method_main("paragon/status", status)
            .with_method_main("paragon/campaign", campaign)
            .with_method_main("paragon/area_objects", area_objects)
            .with_method_main("paragon/journal", journal)
            .with_method_main("paragon/watchdog", watchdog)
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
            // The tactics screen's rows as the script world keeps them
            // (paragon_core::ai::tactics::party_tactics::PartyTactics::of), for a test.
            .with_method_main("paragon/tactics", tactics)
            // Issue #20: a saved game of the original loaded: character, kind and number as the game lists them.
            .with_method_main("paragon/load", load)
            .with_method_main("paragon/save", save)
            .with_method_main("paragon/give", give)
            // The gift screen's give: an item of the party's backpack to a follower
            // (paragon_core::gui::gift::gift_item).
            .with_method_main("paragon/gift", gift)
            // #154: a store's state, and a trade with it as the store screen makes one.
            .with_method_main("paragon/store", store)
            // An item equipped as the inventory screen equips it (equip_item_gui), for a test or a driver.
            .with_method_main("paragon/equip", equip)
            .with_method_main("paragon/use_item", use_item)
            // A creature's quick bars with each slot's item copies and its CanUseAbility answer (#196 gaps).
            .with_method_main("paragon/quickbar", quickbar)
            .with_method_main("paragon/levelup", levelup)
            // The player's keys, mouse and wheel, through the window's own input (remote/input.rs).
            .with_method_main("paragon/input", input::input)
            .with_method_main("paragon/mods", mods)
            .with_method_main("paragon/mod_tools", mod_tools)
            .with_method_main("paragon/mod_tool", mod_tool)
            // What a running game holds that can grow, sampled to find a leak.
            .with_method_main("paragon/memory", memory::memory)
            // Diagnostics (FPS, frame time, GPU render passes) and tracing span timings.
            .with_method_main("paragon/perf", perf::perf);
        // The game's interface movies (the `gui` feature): a pointer, buttons and the wheel, for a test; and the hero
        // made at the creation screen by its movie's messages.
        #[cfg(feature = "gui")]
        let remote = remote
            .with_method_main("paragon/gui", gui)
            .with_method_main("paragon/chargen_options", chargen_options)
            .with_method_main("paragon/chargen_create", chargen);
        #[cfg(feature = "gui")]
        app.add_systems(
            Last,
            gui_input::finish_creation
                .after(crate::frame::LastPhase::WorldLoad)
                .before(crate::frame::LastPhase::PresentGate)
                .run_if(resource_exists::<gui_input::Creating>),
        );
        app.add_plugins((remote, RemoteHttpPlugin::default().with_port(port)))
            .init_resource::<Recording>()
            .init_resource::<input::PendingInput>()
            .init_resource::<status::DeferredRemoteMessages>()
            .add_systems(
                First,
                game_control::finish_quit.run_if(resource_exists::<game_control::QuitRequested>),
            )
            .add_systems(First, (status::drain_deferred_messages, input::drain_input))
            .add_systems(Last, record_frames);
    }
}

/// An invalid-parameters answer (JSON-RPC's -32602) saying what was wrong.
pub(crate) fn bad(message: impl Into<String>) -> BrpError {
    BrpError {
        code: -32602,
        message: message.into(),
        data: None,
    }
}

fn param<'a>(params: Option<&'a Value>, name: &str) -> Option<&'a Value> {
    params.and_then(|p| p.get(name))
}

/// A parameter that is text.
fn param_str<'a>(params: Option<&'a Value>, name: &str) -> Option<&'a str> {
    param(params, name)?.as_str()
}

/// A parameter that is a whole number of no sign.
fn param_u64(params: Option<&Value>, name: &str) -> Option<u64> {
    param(params, name)?.as_u64()
}

/// A parameter that is a whole number.
fn param_i64(params: Option<&Value>, name: &str) -> Option<i64> {
    param(params, name)?.as_i64()
}

/// A parameter that is a number.
fn param_f64(params: Option<&Value>, name: &str) -> Option<f64> {
    param(params, name)?.as_f64()
}

/// A parameter that is true or false.
fn param_bool(params: Option<&Value>, name: &str) -> Option<bool> {
    param(params, name)?.as_bool()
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

/// The object of a tag (`#module`, `#<id>`, or registered tag) from typed resources.
fn object_by_tag(module: u32, tags: &paragon_core::world::module::TagIndex, tag: &str) -> Result<u32, BrpError> {
    // `#<id>` names an object by its id, `#module` the module (which has no tag): for an event to it.
    if let Some(rest) = tag.strip_prefix('#') {
        return match rest {
            "module" => Ok(module),
            _ => rest.parse::<u32>().map_err(|_| bad(format!("no object {tag}"))),
        };
    }
    tags.nth(tag, 0).ok_or_else(|| bad(format!("no object tagged {tag}")))
}

/// The object of a tag, in the world.
fn object_of(world: &World, tag: &str) -> Result<u32, BrpError> {
    object_by_tag(
        world.resource::<paragon_core::world::ActiveModule>().0,
        world.resource::<paragon_core::world::module::TagIndex>(),
        tag,
    )
}

/// The object a value names: an id, or a tag ([`object_of`]).
fn object_named(world: &World, v: &Value) -> Result<u32, BrpError> {
    match v {
        Value::Number(n) => n.as_u64().map(|n| n as u32).ok_or_else(|| bad("an id")),
        Value::String(t) => object_of(world, t),
        _ => Err(bad("a tag or an id")),
    }
}

/// The object a call names by its `tag` ([`object_of`]), which `method` needs.
fn tagged(world: &World, params: Option<&Value>, method: &str) -> Result<u32, BrpError> {
    let tag = param_str(params, "tag").ok_or_else(|| bad(format!("{method} wants a tag")))?;
    object_of(world, tag)
}

/// The object a call names by `id`, else by `tag` ([`object_by_tag`]); none where it names neither.
fn named_object_in(
    module: u32,
    tags: &paragon_core::world::module::TagIndex,
    params: Option<&Value>,
) -> Result<Option<u32>, BrpError> {
    match (param_u64(params, "id"), param_str(params, "tag")) {
        (Some(id), _) => Ok(Some(id as u32)),
        (None, Some(tag)) => object_by_tag(module, tags, tag).map(Some),
        (None, None) => Ok(None),
    }
}

/// The object a call names by `id`, else by `tag` ([`object_of`]); none where it names neither.
fn named_object(world: &World, params: Option<&Value>) -> Result<Option<u32>, BrpError> {
    match (param_u64(params, "id"), param_str(params, "tag")) {
        (Some(id), _) => Ok(Some(id as u32)),
        (None, Some(tag)) => object_of(world, tag).map(Some),
        (None, None) => Ok(None),
    }
}

/// The answer where a call needs the game and the app has none: no install, no script cache or no rules' world (an app
/// still at its start).
fn no_game() -> BrpError {
    bad("no game: the install, the scripts or the rules' world is not there yet")
}

/// Core's script functions over the rules' world for one call (the seam's `with_game`), or [`no_game`].
fn game<T>(
    world: &mut World,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> Result<T, BrpError> {
    rules::with_game(world, call).ok_or_else(no_game)
}

/// Core's world with the parts of a script call, the install, the scripts read so far and the talk tables where they
/// are loaded, for a host's helper made over them (the seam's `with_scripts`), or [`no_game`].
fn scripts<T>(
    world: &mut World,
    call: impl FnOnce(&mut paragon_core::world::World, &paragon_assets::Index, &mut ScriptCache, Option<&Talks>) -> T,
) -> Result<T, BrpError> {
    rules::with_scripts(world, call).ok_or_else(no_game)
}
