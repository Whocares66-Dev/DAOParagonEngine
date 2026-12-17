//! The remote control's way into the interface's movies: the pointer, a message, a variable, a method; and the hero
//! made at the creation screen as a player makes it there.

use crate::remote::inspection::object_json;
use crate::remote::{bad, param, param_f64, param_str};
use crate::ui::gui::remote_hooks::create_hero;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use serde_json::{Value, json};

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

/// Apply the player's choices at the open creation screen and return the hero and messages.
pub(super) fn chargen(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let params = params.unwrap_or_else(|| json!({}));
    let choices: Choices =
        serde_json::from_value(params).map_err(|e| bad(format!("invalid character choices: {e}")))?;
    if choices.sound_set.contains(char::is_whitespace) {
        return Err(bad("soundSet must be a single resource name"));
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
    let messages = create_hero(world, &c, choices.preset).map_err(bad)?;
    let hero = world.resource::<paragon_core::world::ActiveHero>().0;
    let mut answer = object_json(world, hero);
    answer["messages"] = json!(messages);
    Ok(answer)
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
fn creation_checks_the_voice_before_sending_choices() {
    let mut world = World::new();
    let error = world
        .run_system_cached_with(chargen, Some(json!({"soundSet":"invalid name"})))
        .unwrap()
        .unwrap_err();
    assert!(error.message.contains("single resource name"), "{error:?}");
}
