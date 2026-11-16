//! The remote control's way into the interface's movies: the pointer, a message, a variable, a method.

use crate::remote::{bad, param};
use bevy::prelude::*;
use bevy::remote::BrpResult;
use serde_json::{Value, json};

/// The interface's pointer: `action` move, press, release or wheel at (`x`, `y`) in the window's pixels, with `button` (0 left,
/// 1 right, 2 middle) or the wheel's `amount` in notches.
#[cfg(feature = "gui")]
pub(super) fn gui(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let number = |name: &str| param(&params, name).and_then(Value::as_f64);
    let action = param(&params, "action")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("gui wants an action"))?
        .to_owned();
    let (x, y) = (number("x").unwrap_or(0.0), number("y").unwrap_or(0.0));
    if action == "var" {
        let movie = param(&params, "movie").and_then(Value::as_str).unwrap_or("").to_owned();
        let path = param(&params, "path").and_then(Value::as_str).unwrap_or("").to_owned();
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
        let movie = param(&params, "movie").and_then(Value::as_str).unwrap_or("").to_owned();
        let path = param(&params, "path").and_then(Value::as_str).unwrap_or("").to_owned();
        let value = match param(&params, "value") {
            Some(Value::Bool(b)) => paragon_gui::player::ExternalValue::Bool(*b),
            Some(Value::Number(n)) => paragon_gui::player::ExternalValue::Number(n.as_f64().unwrap_or(0.0)),
            Some(Value::String(t)) => paragon_gui::player::ExternalValue::String(t.clone()),
            _ => paragon_gui::player::ExternalValue::Undefined,
        };
        return Ok(json!({ "set": crate::ui::gui::remote_hooks::set_variable(world, &movie, &path, value) }));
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
        let value =
            crate::ui::gui::remote_hooks::invoke(world, &text("movie"), &text("object"), &text("method"), &args);
        return Ok(json!({ "value": value }));
    }
    if action == "send" {
        let text = param(&params, "text").and_then(Value::as_str).unwrap_or("").to_owned();
        crate::ui::gui::remote_hooks::send(world, &text);
        return Ok(json!({ "ok": true }));
    }
    if action == "type" {
        let text = param(&params, "text").and_then(Value::as_str).unwrap_or("").to_owned();
        world
            .resource_mut::<crate::ui::gui::remote_hooks::GuiInput>()
            .type_text(&text);
        return Ok(json!({ "ok": true }));
    }
    world
        .resource_mut::<crate::ui::gui::remote_hooks::GuiInput>()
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
