//! Restore whole trigger lists and apply partial records from older saves.

use super::placed::{placed_of, restored_tag};
use crate::save::area::Trigger;
use crate::save::savegame::{SavedObject, saved_objects::turn_of};
use paragon_assets::AreaSound;
use paragon_core::world::area as area_rules;
use paragon_formats::save::{SavedSound, SavedTrigger};

const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// A trigger as a whole save keeps it: its kind by its class, its template and tag (a tag saved "" is the template's),
/// its outline (each saved point, x, y and z, plus its place: `CCTrigger::LoadFromStruct` 0x0079A7E0) and its region's
/// preset, sounds and music.
pub(in crate::save) fn saved_trigger(s: &SavedTrigger) -> Trigger {
    // `CCTrigger::LoadFromStruct` (0x0079A7E0) -> `CCObject::LoadFromStruct` (0x00698ED0): keeps an empty
    // `TemplateResRef` empty and falls back only an empty `Tag` to `TemplateResRef`, never `Tag` into `TemplateResRef`.
    let template = s.template.as_deref().unwrap_or("").to_owned();
    let tag = restored_tag(&template, s.tag.as_deref().unwrap_or(""));
    let pos = s.position.unwrap_or_default();
    let geometry = s.geometry.clone();
    let class = s.trigger_class();
    let kind = area_rules::trigger_kind(Some(class));
    Trigger {
        placed: placed_of(
            template,
            tag,
            pos,
            turn_of(s.orientation.unwrap_or(IDENTITY)),
            s.active.unwrap_or(true),
            SavedObject::Trigger(Box::new(s.clone())),
        ),
        kind,
        // A save's without one reads 0 (0x00687B9D), as an older save of Paragon's, which kept none.
        class,
        // A region's script is its event script, which the save's restore sets (`apply_saved`).
        script: String::new(),
        outline: Trigger::placed_outline(pos, &geometry),
        geometry,
        reverb: s.reverb.clone().unwrap_or_default(),
        // A sounds region's objects, each put at the region (`CCTriggerAudioVolume::LoadSoundListFromSave` 0x0079A620).
        // Only the sounds region's load reads the list (`CCTriggerAudioVolume::LoadFromStruct` 0x0079AB40: CALL
        // 0x0079A620 at 0x0079AB56, its one caller, after the reverb region's fields, CALL 0x0079A9D0 at 0x0079AB4E): a
        // struct of another class makes no sound objects. With no struct the exe loads nothing and returns 0 (`JZ
        // 0x0079ab65` at 0x0079AB4B); a whole save makes a trigger only from a struct it holds, so there is none to
        // refuse here.
        sounds: if kind == area_rules::SOUNDS_REGION {
            s.sounds.iter().map(|x| area_sound(x, Some(pos))).collect()
        } else {
            Vec::new()
        },
        music: Default::default(),
        saved_music: s.music,
    }
}

/// The triggers of a save of Paragon's from before its lists were whole: it kept the template triggers and music
/// regions (every trigger its script world had, each as the object made from the file's, with the file's template and
/// place, a trigger never moving) and, from adf4a692 on, the reverb and sounds regions' records the audio host held.
/// Each file trigger the save kept (the first saved one at its place of its template or tag, taken once) is kept with
/// what it kept, its audio as `overlay_audio_trigger` lays it; a file template trigger or music region the save does
/// not keep was destroyed and is not made; a reverb or sounds region the save does not keep is the file's (the saves
/// before adf4a692 kept none). The save makes no trigger the file lacks: its records are of the file's triggers.
pub(super) fn overlay_older_triggers(file: &mut Vec<Trigger>, saved: &[SavedTrigger]) {
    let mut taken = vec![false; saved.len()];
    file.retain_mut(|t| {
        let at = t.placed.at.to_array();
        if let Some((i, s)) = saved.iter().enumerate().find(|&(i, s)| {
            !taken[i]
                && s.position.unwrap_or_default() == at
                && (s
                    .template
                    .as_deref()
                    .unwrap_or("")
                    .eq_ignore_ascii_case(&t.placed.template)
                    || s.tag.as_deref().unwrap_or("").eq_ignore_ascii_case(&t.placed.tag))
        }) {
            taken[i] = true;
            if let Some(active) = s.active {
                t.placed.active = active;
            }
            t.placed.saved = Some(SavedObject::Trigger(Box::new(s.clone())));
            overlay_audio_trigger(t, s);
            true
        } else {
            matches!(t.kind, area_rules::REVERB_REGION | area_rules::SOUNDS_REGION)
        }
    });
}

/// An `AreaSound` made from a saved sound object (`CCSoundObject::LoadFromSaveStruct` 0x007C2BE0: every field, the
/// orientation's w as saved). A sounds region's objects are put at the region's position after the load
/// (`CCTriggerAudioVolume::LoadSoundListFromSave` 0x0079A620, `SetPosition`), `at` here.
pub(super) fn area_sound(s: &SavedSound, at: Option<[f32; 3]>) -> AreaSound {
    AreaSound {
        id: s.id,
        event: s.event.clone(),
        tag: s.tag.clone(),
        at: at.unwrap_or(s.position),
        turn: s.orientation,
        active: s.active,
        volume: s.volume,
        pitch: s.pitch,
        fade_in_ms: s.fade_in_ms,
        fade_out_ms: s.fade_out_ms,
        max_distance_mult: s.max_distance_mult,
        cone_inside: s.cone_inside,
        cone_outside: s.cone_outside,
        cone_volume: s.cone_volume,
        present: 0x0F,
        priority: s.priority,
        occludable: s.occludable,
    }
}

/// A trigger the save holds laid over the area's own for what the audio kinds keep: a reverb or sounds region's preset
/// (`CCTriggerAudioReverb::LoadFromStruct` 0x0079A9D0), a sounds region's objects
/// (`CCTriggerAudioVolume::LoadFromStruct` 0x0079AB40, which loads the reverb's fields and then the sound list), a
/// music region's states and delays (`CCTriggerAudioMusicVolume::LoadFromStruct` 0x0079AAA0). A field the saved trigger
/// lacks leaves the file's.
fn overlay_audio_trigger(t: &mut Trigger, s: &SavedTrigger) {
    if matches!(t.kind, area_rules::REVERB_REGION | area_rules::SOUNDS_REGION)
        && let Some(r) = &s.reverb
    {
        t.reverb.clone_from(r);
    }
    if t.kind == area_rules::SOUNDS_REGION && !s.sounds.is_empty() {
        let at = t.placed.at.to_array();
        t.sounds = s.sounds.iter().map(|x| area_sound(x, Some(at))).collect();
    }
    if t.kind == area_rules::MUSIC_REGION {
        t.saved_music = s.music;
    }
}
