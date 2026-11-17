//! The remote control's save and load.

use crate::remote::status::LoadGate;
use crate::remote::{bad, param};
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use serde_json::{Value, json};

/// A saved game of the original loaded (issue #20): `save` as `<character>/<slot>` (`Hero/Slot_4`), or `character`,
/// `kind` (manual, auto, quick) and `number` as Eluvian's game_saves lists them.
pub(super) fn load(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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
    let area = crate::save::savegame::loading::load_game(world, &name).map_err(bad);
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
pub(super) fn save(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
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
            paragon_core::save::ask::SaveKind::Manual.number()
        } else {
            paragon_core::save::ask::SaveKind::Auto.number()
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
            let kind = if manual {
                paragon_core::save::ask::SaveKind::Manual
            } else {
                paragon_core::save::ask::SaveKind::Auto
            };
            let what = crate::save::saving::SaveAsk {
                asked: paragon_core::save::ask::SaveAsked {
                    kind,
                    slot,
                    description: kind.description(name),
                },
                file: file.clone(),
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
    let path = crate::save::capture::save_slots::save_game(world, &name).map_err(bad)?;
    Ok(
        json!({ "saved": name, "path": path.display().to_string(), "bytes": std::fs::metadata(&path).map_or(0, |m| m.len()) }),
    )
}
