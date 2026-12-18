//! A saved area laid over the area's own: its placed objects, triggers, waypoints, sounds, areas of effect.

mod aoe;
mod placed;
#[cfg(test)]
mod placement_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod trigger_tests;
mod triggers;

pub use aoe::{aoe_of, restore_aoe};

use crate::save::area::Area;
use crate::save::savegame::saved_objects::{apply_effects, apply_script_state};
use paragon_formats::save::{SavedArea, SavedEffect, Var};
pub(in crate::save) use triggers::saved_trigger;
use triggers::{area_sound, overlay_older_triggers};

/// The area the save was made in, read from the install and made the area the save left. With a saved struct the
/// engine's load takes each list from the save, none from the .are (`CCArea::ReadFromSave` 0x006882C0: waypoints
/// `ReadWaypointList` 0x0067DE40, placeables `ReadPlaceableList` 0x00683380, triggers `ReadTriggerList` 0x00687AC0,
/// creatures, sounds `ReadSoundList` 0x0067DA40, stores `ReadStoreList` 0x0067AC00, areas of effect
/// `ReadAreaEffectList` 0x0067E0D0): an object the scripts destroyed is not made again, a one-shot trigger among them.
/// The .are's own lists are read only when the area has no struct (`Save::area` gives none for one whose ObjectID is
/// -1, `CCArea::Load` 0x0068B1B0).
///
/// The creatures are chosen as `CCArea::ReadCreatureList` (0x00683820) does, by core's `CreatureSelection` of the
/// save's AreaMinImportance (16020) and the graphics detail `detail` (VideoOptions.GraphicsDetailLevel, #438): the
/// save's creatures it keeps, and the file's creatures it adds (those of importance 1 a save made at 0 lacks, when the
/// detail now adds them).
///
/// A saved creature's or placeable's tag is the save's, and where the save wrote "" its template's resref as saved
/// (`CCObject::LoadFromStruct` 0x00698ED0: 0x00699366 `JNZ` past 0x00699377, which copies field 3 TemplateResRef over
/// the empty 16222, then `SetTag` 0x00696590 at 0x0069939D; core's `area_rules::names`). Never a tag of the .are's: a
/// wolf saved without one is `pre200cr_wolf`, not the `pre200cr_wolf_t11` the file's first wolf has (#438).
///
/// A save of Paragon's from before its lists were whole (`SavedArea::whole` false) kept the file's triggers alone, and
/// from adf4a692 its sound objects and its regions' audio: the file's triggers are kept where the save kept them, with
/// their audio laid over, so that one destroyed is not made again here either (`overlay_older_triggers`); its sound objects
/// where it has some.
pub fn overlay_area(area: &mut Area, saved: &SavedArea, detail: i32) {
    let sel = paragon_core::world::area_index::CreatureSelection::of(detail, Some(saved.min_creature_importance));
    area.saved_id = Some(saved.id);
    area.min_importance = Some(sel.area_min);
    // The rooms it had seen (SavegameAreaRoomsViewed), given to the area object as it is made (`CCArea::Load`
    // 0x0068B1B0).
    area.saved_rooms_seen = rooms_seen(saved);
    area.saved_state = Some((saved.vars.clone(), saved.effects.clone()));
    // The areas of effect (`CCArea::ReadAreaEffectList` 0x0067E0D0): the save's, an original's too. With a struct the
    // reader takes its list (0x0067E12C `CMP dword ptr [ECX],EBP; JZ 0x0067e22a` passes, 0x0067E157 `JZ 0x0067e22a`
    // passes on the field) and leaves at 0x0067E225 `JMP 0x0067e31d`, never reaching the .are's AreaEffectList.
    area.saved_aoes = saved.aoe_objects.clone();
    // The sound list (CCArea's sound-list load 0x0067DA40, DAOLib dev/AUDIO.md Q5): an area with a saved struct takes
    // its sound objects from the save alone, each made by CCSoundObject::LoadFromSaveStruct 0x007C2BE0, which keeps
    // Active as saved (the `.are`'s load goes through SetActive). A save of Paragon's from before they were kept has
    // none: the file's stay. A whole save's list is taken as it is, an empty one too: with a struct and its field
    // 0x0067DAC7 `JZ 0x0067db8c` passes and 0x0067DB87 `JMP 0x0067dc81` skips the .are's SoundList.
    if saved.whole || !saved.sound_objects.is_empty() {
        area.sounds = saved.sound_objects.iter().map(|s| area_sound(s, None)).collect();
    }
    placed::overlay_placed(area, saved, sel);
    // The triggers (0x00687AC0): the save's alone. 0x00687AE7 `CMP dword ptr [ESI],EBP` / 0x00687B10 `JZ 0x00687d1a`
    // goes to the .are's TriggerList only with no struct; with one, each trigger of the field 16012 is made by its
    // class (16112, `PUSH 0x3ef0` at 0x00687C26) and the branch leaves at 0x00687D15 `JMP 0x00687e98`, so a trigger the
    // save lacks is not made: no fallback, an empty list too. Its outline is the saved points plus its place
    // (`CCTrigger::LoadFromStruct` 0x0079A7E0).
    if saved.whole {
        area.triggers = saved.triggers.iter().map(saved_trigger).collect();
    } else {
        overlay_older_triggers(&mut area.triggers, &saved.triggers);
    }
}

/// What the save tree kept of the area object `area`, put on the object made for it: its variables over the file's, and
/// its effects. Nothing for an area the world does not hold.
pub fn apply_area_state(world: &mut paragon_core::world::World, area: u32, vars: &[Var], effects: &[SavedEffect]) {
    apply_script_state(world, area, vars, "");
    apply_effects(world, area, effects, true);
}

pub(in crate::save) fn rooms_seen(saved: &SavedArea) -> Vec<i32> {
    saved
        .rooms_viewed
        .iter()
        .filter_map(|&r| i32::try_from(r).ok())
        .collect()
}
