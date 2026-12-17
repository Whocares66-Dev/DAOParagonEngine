//! The remote control's way into the interface's movies: the pointer, a message, a variable, a method; and the hero
//! made at the creation screen as a player makes it there.

use crate::remote::inspection::object_json;
use crate::remote::{bad, param, param_f64, param_str};
use crate::ui::gui::SharedTree;
use crate::ui::gui::remote_hooks::{Creation, create_hero};
use crate::world::level::figures::Paperdoll;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use serde_json::{Value, json};
use std::time::Instant;

/// The interface's pointer: `action` move, press, release or wheel at (`x`, `y`) in the window's pixels, with `button`
/// (0 left, 1 right, 2 middle) or the wheel's `amount` in notches.
#[cfg(feature = "gui")]
pub(super) fn gui(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let number = |name: &str| param_f64(params.as_ref(), name);
    let action = param_str(params.as_ref(), "action")
        .ok_or_else(|| bad("gui wants an action"))?
        .to_owned();
    let (x, y) = (number("x").unwrap_or(0.0), number("y").unwrap_or(0.0));
    if action == "var" {
        let movie = param_str(params.as_ref(), "movie").unwrap_or("").to_owned();
        let path = param_str(params.as_ref(), "path").unwrap_or("").to_owned();
        return Ok(json!({ "value": crate::ui::gui::remote_hooks::variable(world, &movie, &path) }));
    }
    if action == "probe" {
        world
            .resource_mut::<crate::ui::gui::remote_hooks::GuiInput>()
            .point(x, y);
        // The pointer is given to the movies on the next frame: the answer is of the one before. Ask again.
        let found: Vec<Value> = crate::ui::gui::remote_hooks::probe(world)
            .into_iter()
            .map(|(movie, any, handler)| json!({ "movie": movie, "any": any, "handler": handler }))
            .collect();
        return Ok(json!({ "entities": found }));
    }
    if action == "set" {
        let movie = param_str(params.as_ref(), "movie").unwrap_or("").to_owned();
        let path = param_str(params.as_ref(), "path").unwrap_or("").to_owned();
        let value = match param(params.as_ref(), "value") {
            Some(Value::Bool(b)) => paragon_gui::player::ExternalValue::Bool(*b),
            Some(Value::Number(n)) => paragon_gui::player::ExternalValue::Number(n.as_f64().unwrap_or(0.0)),
            Some(Value::String(t)) => paragon_gui::player::ExternalValue::String(t.clone()),
            _ => paragon_gui::player::ExternalValue::Undefined,
        };
        return Ok(json!({ "set": crate::ui::gui::remote_hooks::set_variable(world, &movie, &path, value) }));
    }
    if action == "invoke" {
        let text = |name: &str| param_str(params.as_ref(), name).unwrap_or("").to_owned();
        let args: Vec<paragon_gui::player::ExternalValue> = param(params.as_ref(), "args")
            .and_then(Value::as_array)
            .map_or_default(|a| {
                a.iter()
                    .map(|v| match v {
                        Value::Bool(b) => paragon_gui::player::ExternalValue::Bool(*b),
                        Value::Number(n) => paragon_gui::player::ExternalValue::Number(n.as_f64().unwrap_or(0.0)),
                        Value::String(t) => paragon_gui::player::ExternalValue::String(t.clone()),
                        _ => paragon_gui::player::ExternalValue::Null,
                    })
                    .collect()
            });
        let value =
            crate::ui::gui::remote_hooks::invoke(world, &text("movie"), &text("object"), &text("method"), &args);
        return Ok(json!({ "value": value }));
    }
    if action == "send" {
        let text = param_str(params.as_ref(), "text").unwrap_or("").to_owned();
        crate::ui::gui::remote_hooks::send(world, &text);
        return Ok(json!({ "ok": true }));
    }
    if action == "type" {
        let text = param_str(params.as_ref(), "text").unwrap_or("").to_owned();
        world
            .resource_mut::<crate::ui::gui::remote_hooks::GuiInput>()
            .type_text(&text);
        return Ok(json!({ "ok": true }));
    }
    crate::ui::gui::remote_hooks::act(
        world,
        &action,
        (x, y),
        number("button").unwrap_or(0.0) as u8,
        number("amount").unwrap_or(1.0) as f32,
    )
    .map_err(bad)?;
    Ok(json!({ "ok": true }))
}

/// The last two creation messages leave the stage. Keep rendering until both the portrait
/// and full-body screenshot belong to the current figure, even when a previous readback is in flight.
#[derive(Resource)]
pub(super) struct Creating {
    id: u64,
    generation: u32,
    started: Instant,
    creation: Creation,
}

#[derive(Resource)]
struct CreationResult {
    id: u64,
    result: Result<Value, String>,
}

fn generation(world: &World) -> u32 {
    world
        .get_resource::<crate::scripting::rules::RulesReplaced>()
        .map_or(0, |s| s.0)
}

fn pictures_ready(world: &mut World) -> bool {
    let Ok(source) = world.query_filtered::<Entity, With<Paperdoll>>().single(world) else {
        return false;
    };
    world.resource::<crate::ui::portrait::Studio>().paper_source == Some(source)
        && world
            .resource::<crate::ui::paperdoll::CharGenScreenshot>()
            .drawn_for(source)
}

/// Finish once, even if the client disconnects. A closed screen or replaced world cancels
/// the request without delivering the old hero's end message into another campaign.
pub(super) fn finish_creation(world: &mut World) {
    let pending = world.resource::<Creating>();
    let interrupted = pending.generation != generation(world)
        || world.resource::<SharedTree>().lock().front_end != 1
        || pending.creation.hero != world.resource::<paragon_core::world::ActiveHero>().0;
    let timed_out = pending.started.elapsed() >= crate::ui::loadscreen::WAIT_STALL;
    if !interrupted && !timed_out && !pictures_ready(world) {
        return;
    }
    let Creating { id, creation, .. } = world.remove_resource::<Creating>().unwrap();
    let hero = creation.hero;
    let result = if interrupted {
        Err("character creation interrupted".to_owned())
    } else if timed_out {
        Err("character pictures did not render in time".to_owned())
    } else {
        creation.finish(world).map(|messages| {
            let mut answer = object_json(world, hero);
            answer["messages"] = json!(messages);
            answer
        })
    };
    world.insert_resource(CreationResult { id, result });
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Choices {
    race: Option<i32>,
    gender: Option<i32>,
    class: Option<i32>,
    background: Option<i32>,
    #[serde(default)]
    preset: u32,
    #[serde(default)]
    sound_set: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    attributes: Vec<(i32, i32)>,
    #[serde(default)]
    abilities: Vec<i32>,
}

/// Start a creation or read its result. Only the initial request applies choices. The driver
/// polls the returned ticket while the two offscreen targets render on subsequent frames.
pub(super) fn chargen(In(params): In<Option<Value>>, world: &mut World, mut sequence: Local<u64>) -> BrpResult {
    let params = params.unwrap_or_else(|| json!({}));
    if let Some(ticket) = params.get("result") {
        let id = ticket.as_u64().ok_or_else(|| bad("invalid creation ticket"))?;
        if world.get_resource::<Creating>().is_some_and(|s| s.id == id) {
            return Ok(json!({ "creating": id }));
        }
        let finished = world
            .get_resource::<CreationResult>()
            .filter(|s| s.id == id)
            .ok_or_else(|| bad("unknown creation ticket"))?;
        return finished.result.clone().map_err(bad);
    }
    if world.contains_resource::<Creating>() {
        return Err(bad("character creation already in progress"));
    }
    let choices: Choices =
        serde_json::from_value(params).map_err(|e| bad(format!("invalid character choices: {e}")))?;
    if choices.sound_set.contains(char::is_whitespace) {
        return Err(bad("soundSet must be a single resource name"));
    }
    // Selective PARAGON_GUI builds can have a creation movie without a portrait studio.
    if !world.contains_resource::<crate::ui::portrait::Studio>()
        || !world.contains_resource::<crate::ui::paperdoll::CharGenScreenshot>()
    {
        return Err(bad("character creation requires the chargen and portraits movies"));
    }
    let c = paragon_core::game_modes::chargen::Chargen {
        gender: choices.gender.unwrap_or(1),
        race: choices.race.unwrap_or(3),
        class: choices.class.unwrap_or(2),
        background: choices.background.unwrap_or(4),
        sound_set: choices.sound_set,
        attributes: choices.attributes,
        abilities: choices.abilities,
        name: choices.name,
        exit: None,
    };
    let creation = create_hero(world, &c, choices.preset).map_err(bad)?;
    *sequence += 1;
    let id = *sequence;
    world.remove_resource::<CreationResult>();
    world.insert_resource(Creating {
        id,
        generation: generation(world),
        started: Instant::now(),
        creation,
    });
    Ok(json!({ "creating": id }))
}

#[test]
fn malformed_choices_are_rejected_before_character_creation() {
    for bad in [json!(-1), json!(0.5), json!("1"), json!(null), json!(4294967296_u64)] {
        assert!(serde_json::from_value::<Choices>(json!({"preset": bad})).is_err());
    }
    assert!(serde_json::from_value::<Choices>(json!({"attributes": [[1]]})).is_err());
    assert_eq!(serde_json::from_value::<Choices>(json!({})).unwrap().preset, 0);
}

#[test]
fn creation_checks_the_voice_and_renderers_before_sending_choices() {
    let mut world = World::new();
    for (choices, expected) in [
        (json!({"soundSet":"invalid name"}), "single resource name"),
        (json!({}), "chargen and portraits"),
        (json!({"result": 1}), "unknown creation ticket"),
    ] {
        let error = world
            .run_system_cached_with(chargen, Some(choices))
            .unwrap()
            .unwrap_err();
        assert!(error.message.contains(expected), "{error:?}");
        assert!(!world.contains_resource::<Creating>());
    }
}
