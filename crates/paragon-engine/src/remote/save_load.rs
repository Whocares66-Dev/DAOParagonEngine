//! The remote control's save and load.

use crate::remote::inspection::object_component;
use crate::remote::status::LoadGate;
use crate::remote::{bad, param_bool, param_i64, param_str};
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::world::{ActiveHero, state::object::Object};
use serde_json::{Value, json};

/// A saved game of the original loaded (issue #20): `save` as `<character>/<slot>` (`Hero/Slot_4`), or `character`,
/// `kind` (manual, auto, quick) and `number` as Eluvian's game_saves lists them.
pub(super) fn load(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let name = if let Some(save) = param_str(params.as_ref(), "save") {
        save.to_owned()
    } else {
        let character = param_str(params.as_ref(), "character")
            .ok_or_else(|| bad("load wants a save, or a character, kind and number"))?;
        let number = param_i64(params.as_ref(), "number").unwrap_or(1);
        // The engine's save kinds (manual 0, auto 1, quick 2), named as their folders are (`SaveGame::SlotPrefix`).
        let kind = match param_str(params.as_ref(), "kind").unwrap_or("manual") {
            "auto" => 1,
            "quick" => 2,
            _ => 0,
        };
        let prefix = paragon_core::gui::panels::saves::slot_prefix(kind);
        format!("{character}/{prefix}{number}")
    };
    // A conversation is a stack mode that takes no request until it is over (GameModeDialog): a load asked in one
    // would wait in the controller's queue and land when the talk ends. Refused, as Eluvian's load refuses it.
    if world
        .get_resource::<paragon_core::game_modes::game_mode_controller::GameModeController>()
        .is_some_and(|c| c.mode() == paragon_core::gui::GameMode::Dialog)
    {
        return Err(bad("a load is not taken during a conversation: answer or end it first"));
    }
    let gate = LoadGate::open(world);
    let queued = crate::save::savegame::loading::load_game_tracked(world, &name).map_err(bad);
    if let Some(gate) = gate {
        gate.close(world);
    }
    let (request_id, area) = queued?;
    // As the load screen's load: the screens let go, the front end the game's (#159).
    #[cfg(feature = "gui")]
    crate::ui::saves::into_game(world);
    // Background preparation, teardown, and spawning happen in later frames; report the queued state and request ID
    // so callers can observe terminal completion or failure via `paragon/status`.
    Ok(json!({
        "status": "queued",
        "requestId": request_id,
        "save": name,
        "area": area,
        "loading": true
    }))
}

/// The running game saved in vanilla `.das` + `.das.met` format (with any mod co-save). By default into Paragon's own
/// characters folder (`PARAGON_SAVES/Characters`, else `<Documents>/BioWare/Dragon Age/Characters`), loaded again with
/// `paragon/load` of `own:<character>/<slot>`. With `format` "original", into a new slot of that character in the
/// player's profile (never overwriting an existing slot). The result lists what the writer could not write and any
/// duplicate ids.
pub(super) fn save(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    // As the game saves, in the loading mode under the Saving scene (saving.rs): `quick` as the quicksave key does.
    if param_str(params.as_ref(), "kind") == Some("quick") {
        let asked = if param_bool(params.as_ref(), "ignore_save_gate") == Some(true) {
            crate::save::saving::quicksave_ignoring_gate(world)
        } else {
            crate::save::saving::quicksave(world)
        };
        return Ok(
            json!({ "asked": "quick", "taken": asked, "busy": world.resource::<crate::save::saving::Saving>().busy() }),
        );
    }
    // `kind` "manual" (`slot`, default 1, and `name`) or "auto": as the save screen and DoAutoSave ask, in the loading
    // mode.
    if let Some(kind @ ("manual" | "auto")) = param_str(params.as_ref(), "kind") {
        let name = param_str(params.as_ref(), "name").unwrap_or_default().to_owned();
        let slot = param_i64(params.as_ref(), "slot").unwrap_or(1) as i32;
        let hero = world.resource::<ActiveHero>().0;
        let character = object_component::<Object>(world, hero)
            .map_or_default(|h| h.name.text.clone().unwrap_or_else(|| h.tag.clone()));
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
        // As the game's handler does (0x006D1C60), a save its gate refuses is not taken (and said so here);
        // `ignore_save_gate` takes it anyway, for tests of a state the game never offers a save in.
        let taken = if param_bool(params.as_ref(), "ignore_save_gate") == Some(true) {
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
                replace: !manual || slot >= 0,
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
    let name = param_str(params.as_ref(), "name")
        .ok_or_else(|| bad("save wants a name"))?
        .to_owned();
    if param_str(params.as_ref(), "format") == Some("original") {
        let base = param_str(params.as_ref(), "base");
        let slot = param_str(params.as_ref(), "slot");
        let blank = param_bool(params.as_ref(), "blank").unwrap_or(false);
        let made = crate::save::savewrite::save_original(world, base, slot, &name, blank).map_err(bad)?;
        #[cfg(feature = "gui")]
        if !blank && let Some(picture) = world.get_resource::<crate::ui::picture::Picture>() {
            picture.ask_to_folder(made.folder.clone());
        }
        crate::save::profile::write_current(world);
        let w = &made.written;
        return Ok(json!({
            "saved": name, "format": "original", "character": made.character, "slot": made.slot,
            "load": format!("{}/{}", made.character, made.slot),
            "folder": made.folder.display().to_string(), "path": made.das.display().to_string(), "bytes": made.bytes,
            "created": w.created, "removed": w.removed, "renumbered": w.renumbered,
            "unwritten": w.unwritten, "report": w.report, "duplicateIds": w.duplicate_ids,
        }));
    }
    let slot = param_str(params.as_ref(), "slot");
    // Run mod co-save capture (`ModStage::OnSaveCapture`) so direct remote saves serialize current mod state rather
    // than stale data left from a previous load or menu save.
    crate::mods::cosave::capture_cosave_now(world);
    // Only allow replacing an existing slot when the caller explicitly named one; auto-allocated slots are create-only.
    let replace = slot.is_some();
    let made = crate::save::savewrite::save_own_slot(
        world,
        slot,
        &name,
        paragon_core::save::ask::SaveKind::Manual.number(),
        replace,
    )
    .map_err(bad)?;
    #[cfg(feature = "gui")]
    if let Some(picture) = world.get_resource::<crate::ui::picture::Picture>() {
        picture.ask_to_folder(made.folder.clone());
    }
    crate::save::profile::write_current(world);
    let w = &made.written;
    Ok(json!({
        "saved": name, "character": made.character, "slot": made.slot,
        "load": format!("own:{}/{}", made.character, made.slot),
        "folder": made.folder.display().to_string(), "path": made.das.display().to_string(), "bytes": made.bytes,
        "created": w.created, "removed": w.removed, "renumbered": w.renumbered,
        "unwritten": w.unwritten, "report": w.report, "duplicateIds": w.duplicate_ids,
    }))
}
