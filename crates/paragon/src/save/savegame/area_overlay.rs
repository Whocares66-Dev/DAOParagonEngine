//! A saved area laid over the area's own: its placed objects, triggers, waypoints, sounds, areas of effect.

use crate::save::savegame::SavedObject;
use crate::save::savegame::saved_objects::{effect_of, set_vars, turn_of};
use crate::vector::ToCore;
use crate::world::area::{Area, Placed};
use bevy::prelude::*;
use daolib_sys::save::{SavedEffect, SavedTrigger, SavedWaypoint, Var};
use paragon_core::world::area::template_name;
use paragon_core::world::state::object::ObjectType;

/// The area the save was made in, read from the install and made the area the save left. With a saved struct the engine's load
/// takes each list from the save, none from the .are (`CCArea::ReadFromSave` 0x006882C0: waypoints `ReadWaypointList`
/// 0x0067DE40, placeables `ReadPlaceableList` 0x00683380, triggers `ReadTriggerList` 0x00687AC0, creatures, sounds
/// `ReadSoundList` 0x0067DA40, stores `ReadStoreList` 0x0067AC00, areas of effect `ReadAreaEffectList` 0x0067E0D0): an object the scripts
/// destroyed is not made again, a one-shot trigger among them. The .are's own lists are read only when the area has no struct
/// (`Save::area` gives none for one whose ObjectID is -1, `CCArea::Load` 0x0068B1B0).
///
/// The creatures are chosen as `CCArea::ReadCreatureList` (0x00683820) does, by core's `CreatureSelection` of the save's
/// AreaMinImportance (16020) and the graphics detail `detail` (VideoOptions.GraphicsDetailLevel, #438): the save's creatures
/// it keeps, and the file's creatures it adds (those of importance 1 a save made at 0 lacks, when the detail now adds them).
///
/// A saved creature's or placeable's tag is the save's, and where the save wrote "" its template's resref as saved
/// (`CCObject::LoadFromStruct` 0x00698ED0: 0x00699366 `JNZ` past 0x00699377, which copies field 3 TemplateResRef over the
/// empty 16222, then `SetTag` 0x00696590 at 0x0069939D; core's `area_rules::names`). Never a tag of the .are's: a wolf saved
/// without one is `pre200cr_wolf`, not the `pre200cr_wolf_t11` the file's first wolf has (#438).
///
/// A save of Paragon's from before its lists were whole (`SavedArea::whole` false) kept the file's triggers alone, and from
/// adf4a692 its sound objects and its regions' audio: the file's triggers are kept where the save kept them, with their audio
/// laid over, so that one destroyed is not made again here either (`older_triggers`); its sound objects where it has some.
pub fn overlay_area(area: &mut Area, saved: &daolib_sys::save::SavedArea, detail: i32) {
    let sel = paragon_core::world::area_index::CreatureSelection::of(detail, Some(saved.min_creature_importance));
    area.saved_id = Some(saved.id);
    area.min_importance = Some(sel.area_min);
    // The rooms it had seen (SavegameAreaRoomsViewed), given to the area object as it is made (`CCArea::Load` 0x0068B1B0).
    area.saved_rooms_seen = saved
        .rooms_viewed
        .iter()
        .filter_map(|&r| i32::try_from(r).ok())
        .collect();
    area.saved_state = Some((saved.vars.clone(), saved.effects.clone()));
    // The areas of effect (`CCArea::ReadAreaEffectList` 0x0067E0D0): the save's, an original's too. With a struct the reader
    // takes its list (0x0067E12C `CMP dword ptr [ECX],EBP; JZ 0x0067e22a` passes, 0x0067E157 `JZ 0x0067e22a` passes on the
    // field) and leaves at 0x0067E225 `JMP 0x0067e31d`, never reaching the .are's AreaEffectList.
    area.saved_aoes = saved.aoe_objects.clone();
    // The sound list (CCArea's sound-list load 0x0067DA40, DAOLib dev/AUDIO.md Q5): an area with a saved struct takes its sound
    // objects from the save alone, each made by CCSoundObject::LoadFromSaveStruct 0x007C2BE0, which keeps Active as saved
    // (the `.are`'s load goes through SetActive). A save of Paragon's from before they were kept has none: the file's stay.
    // A whole save's list is taken as it is, an empty one too: with a struct and its field 0x0067DAC7 `JZ 0x0067db8c` passes
    // and 0x0067DB87 `JMP 0x0067dc81` skips the .are's SoundList.
    if saved.whole || !saved.sound_objects.is_empty() {
        area.sounds = saved.sound_objects.iter().map(|s| area_sound(s, None)).collect();
    }
    let saved_creatures: Vec<Placed> = saved
        .creatures
        .iter()
        .map(|c| Placed {
            tag: paragon_core::world::area::names(&c.template, &c.tag).1,
            template: template_name(&c.template).to_owned(),
            at: Vec3::from_array(c.position),
            turn: turn_of(c.orientation),
            active: c.active,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            importance: Some(c.importance),
            // A saved creature is made by `CCCreature::Load` with no .are instance (`CCArea::ReadCreatureList` 0x00683820,
            // its save list's loop), and its save struct has no WeaponsDrawn (`LoadFromStruct` 0x006BE980), so combat data
            // +0xA is its template's, which no shipped template sets: false.
            weapons_drawn: false,
            state: 0,
            rooms: (-1, -1),
            map_note: None,
            fields: Default::default(),
            reactions: Default::default(),
            saved: Some(SavedObject::Creature(Box::new(c.clone()))),
        })
        .collect();
    let placeables: Vec<Placed> = saved
        .placeables
        .iter()
        .map(|p| Placed {
            tag: paragon_core::world::area::names(&p.template, &p.tag).1,
            template: template_name(&p.template).to_owned(),
            at: Vec3::from_array(p.position),
            turn: turn_of(p.orientation),
            active: p.active,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            importance: None,
            weapons_drawn: false,
            state: p.state.max(0),
            // A save keeps no RoomIDs: the file's placeable at its X and Y gives them (core's `saved_placeable_rooms`).
            rooms: paragon_core::world::area::saved_placeable_rooms(
                paragon_core::math::Vec2::new(p.position[0], p.position[1]),
                area.placeables.iter().map(|f| (f.at.truncate().core(), f.rooms)),
            ),
            map_note: None,
            // Its InteractRadius as saved (`CCObject::LoadFromStruct` 0x00698ED0 reads 0x3F86 where the record has it, 0x006993D5),
            // over its template's as the area's instances are.
            fields: daolib_sys::InstanceFields {
                interact_radius: p.interaction_radius,
                ..Default::default()
            },
            reactions: Default::default(),
            saved: Some(SavedObject::Placeable(Box::new(p.clone()))),
        })
        .collect();
    // The save's creatures it keeps, then the file's it makes (core's `CreatureSelection::choose`).
    area.creatures = sel.choose(saved_creatures, std::mem::take(&mut area.creatures), |c| c.importance);
    area.placeables = placeables;
    // The stores as saved (the area's load takes the save's list, 0x0067AC00), each built from its template and then
    // given what the save kept; a tag the save wrote "" is the template's resref. A save has no Active for a store: the
    // file's store of that template gives it. A save of Paragon's from before #154 kept a count, read as none: the file's
    // stay, as their templates have them.
    if saved.whole || !saved.stores.is_empty() {
        area.stores = saved
            .stores
            .iter()
            .map(|s| {
                let file = area
                    .stores
                    .iter()
                    .find(|f| f.template.eq_ignore_ascii_case(&s.template));
                Placed {
                    tag: paragon_core::world::area::names(&s.template, &s.tag).1,
                    template: s.template.clone(),
                    at: Vec3::from_array(s.position),
                    turn: Quat::IDENTITY,
                    active: file.is_none_or(|f| f.active),
                    vars: Vec::new(),
                    floats: Vec::new(),
                    texts: Vec::new(),
                    importance: None,
                    weapons_drawn: false,
                    state: 0,
                    rooms: (-1, -1),
                    map_note: None,
                    fields: Default::default(),
                    reactions: Default::default(),
                    saved: Some(SavedObject::Store(Box::new(s.clone()))),
                }
            })
            .collect();
    }
    // The triggers (0x00687AC0): the save's alone. 0x00687AE7 `CMP dword ptr [ESI],EBP` / 0x00687B10 `JZ 0x00687d1a` goes to
    // the .are's TriggerList only with no struct; with one, each trigger of the field 16012 is made by its class (16112,
    // `PUSH 0x3ef0` at 0x00687C26) and the branch leaves at 0x00687D15 `JMP 0x00687e98`, so a trigger the save lacks is not
    // made: no fallback, an empty list too. Its outline is the saved points plus its place (`CCTrigger::LoadFromStruct`
    // 0x0079A7E0).
    area.triggers = if saved.whole {
        saved.triggers.iter().map(saved_trigger).collect()
    } else {
        older_triggers(&area.triggers, &saved.triggers)
    };
    // The waypoints (0x0067DE40): the save's, each with its map note (`CCWayPoint::Load` 0x007C4520). 0x0067DE9C `JZ
    // 0x0067df9a` (no struct) and 0x0067DEC7 `JZ 0x0067df9a` (no field 16015) are the only ways to the .are's WaypointList;
    // the save's branch ends at 0x0067DF95 `JMP 0x0067e0aa`. Paragon's saves have kept every waypoint of the area since their
    // first (b7af59b8, capture.rs `area_of`).
    area.waypoints = saved.waypoints.iter().map(saved_waypoint).collect();
}

/// A placed object of a save's, with nothing of the file's: no VarTable of its own (the save's variables go over its
/// template's, `apply_saved`) and no instance fields.
fn placed_of(template: String, tag: String, at: [f32; 3], turn: [f32; 4], active: bool, saved: SavedObject) -> Placed {
    Placed {
        template,
        tag,
        at: Vec3::from_array(at),
        turn: turn_of(turn),
        active,
        vars: Vec::new(),
        floats: Vec::new(),
        texts: Vec::new(),
        importance: None,
        weapons_drawn: false,
        state: 0,
        rooms: (-1, -1),
        map_note: None,
        fields: Default::default(),
        reactions: Default::default(),
        saved: Some(saved),
    }
}

/// A trigger as a whole save keeps it: its kind by its class, its template and tag (a tag saved "" is the template's), its
/// outline (each saved point, x, y and z, plus its place: `CCTrigger::LoadFromStruct` 0x0079A7E0) and its region's preset,
/// sounds and music.
fn saved_trigger(s: &SavedTrigger) -> crate::world::area::Trigger {
    let (template, tag) = paragon_core::world::area::names(&s.template, &s.tag);
    let [x, y, _] = s.position;
    let geometry = s.geometry.clone();
    let kind = paragon_core::world::area::trigger_kind(s.trigger_type);
    crate::world::area::Trigger {
        placed: placed_of(
            template,
            tag,
            s.position,
            s.orientation,
            s.active,
            SavedObject::Trigger(Box::new(s.clone())),
        ),
        kind,
        // A save's without one reads 0 (0x00687B9D), as an older save of Paragon's, which kept none.
        class: s.trigger_type.unwrap_or(0),
        // A region's script is its event script, which the save's restore sets (`apply_saved`).
        script: String::new(),
        outline: geometry.iter().map(|p| Vec2::new(x + p[0], y + p[1])).collect(),
        geometry,
        reverb: s.reverb.clone().unwrap_or_default(),
        // A sounds region's objects, each put at the region (`CCTriggerAudioVolume::LoadSoundListFromSave` 0x0079A620).
        // Only the sounds region's load reads the list (`CCTriggerAudioVolume::LoadFromStruct` 0x0079AB40: CALL 0x0079A620
        // at 0x0079AB56, its one caller, after the reverb region's fields, CALL 0x0079A9D0 at 0x0079AB4E): a struct of
        // another class makes no sound objects. With no struct the exe loads nothing and returns 0 (`JZ 0x0079ab65` at
        // 0x0079AB4B); a whole save makes a trigger only from a struct it holds, so there is none to refuse here.
        sounds: if kind == paragon_core::world::area::SOUNDS_REGION {
            s.sounds.iter().map(|x| area_sound(x, Some(s.position))).collect()
        } else {
            Vec::new()
        },
        music: Default::default(),
        saved_music: s.music,
    }
}

/// The triggers of a save of Paragon's from before its lists were whole: it kept the template triggers and music regions (every
/// trigger its script world had, each as the object made from the file's, with the file's template and place, a trigger never
/// moving) and, from adf4a692 on, the reverb and sounds regions' records the audio host held. Each file trigger the save kept
/// (the first saved one at its place of its template or tag, taken once) is kept with what it kept, its audio as `overlay_audio_trigger`
/// lays it; a file template trigger or music region the save does not keep was destroyed and is not made; a reverb or sounds
/// region the save does not keep is the file's (the saves before adf4a692 kept none). The save makes no trigger the file lacks:
/// its records are of the file's triggers.
fn older_triggers(file: &[crate::world::area::Trigger], saved: &[SavedTrigger]) -> Vec<crate::world::area::Trigger> {
    use paragon_core::world::area as area_rules;
    let mut taken = vec![false; saved.len()];
    let mut out = Vec::new();
    for t in file {
        let at = t.placed.at.to_array();
        let found = (0..saved.len()).find(|&i| {
            let s = &saved[i];
            !taken[i]
                && s.position == at
                && (s.template.eq_ignore_ascii_case(&t.placed.template) || s.tag.eq_ignore_ascii_case(&t.placed.tag))
        });
        match found {
            Some(i) => {
                taken[i] = true;
                let mut t = t.clone();
                t.placed.active = saved[i].active;
                t.placed.saved = Some(SavedObject::Trigger(Box::new(saved[i].clone())));
                overlay_audio_trigger(&mut t, &saved[i]);
                out.push(t);
            }
            None if matches!(t.kind, area_rules::REVERB_REGION | area_rules::SOUNDS_REGION) => out.push(t.clone()),
            None => {}
        }
    }
    out
}

/// A waypoint as the save keeps it: WPT1 has no TemplateResRef (its writer 0x007C3C30 writes the base's ObjectID, Position,
/// Orientation, Active and Tag alone), so a restored one has no resref.
fn saved_waypoint(s: &SavedWaypoint) -> Placed {
    let (template, tag) = (String::new(), s.tag.clone());
    Placed {
        map_note: s.map_note,
        ..placed_of(
            template,
            tag,
            s.position,
            s.orientation,
            s.active,
            SavedObject::Waypoint(s.clone()),
        )
    }
}

/// An `AreaSound` made from a saved sound object (`CCSoundObject::LoadFromSaveStruct` 0x007C2BE0: every field, the
/// orientation's w as saved). A sounds region's objects are put at the region's position after the load
/// (`CCTriggerAudioVolume::LoadSoundListFromSave` 0x0079A620, `SetPosition`), `at` here.
fn area_sound(s: &daolib_sys::save::SavedSound, at: Option<[f32; 3]>) -> daolib_sys::AreaSound {
    daolib_sys::AreaSound {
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
/// (`CCTriggerAudioReverb::LoadFromStruct` 0x0079A9D0), a sounds region's objects (`CCTriggerAudioVolume::LoadFromStruct`
/// 0x0079AB40, which loads the reverb's fields and then the sound list), a music region's states and delays
/// (`CCTriggerAudioMusicVolume::LoadFromStruct` 0x0079AAA0). A field the saved trigger lacks leaves the file's.
fn overlay_audio_trigger(t: &mut crate::world::area::Trigger, s: &SavedTrigger) {
    if matches!(t.kind, 3 | 4)
        && let Some(r) = &s.reverb
    {
        t.reverb.clone_from(r);
    }
    if t.kind == 4 && !s.sounds.is_empty() {
        let at = t.placed.at.to_array();
        t.sounds = s.sounds.iter().map(|x| area_sound(x, Some(at))).collect();
    }
    if t.kind == 5 {
        t.saved_music = s.music;
    }
}

/// An area of effect as the save keeps it (0x007E4C70, DAOLib dev/script_commands/aoe.md): its object's place, facing
/// and event script, and its own fields. Not the creatures inside: no field of the creature's keeps its +0xBA8, which
/// its crossings build again after a load. `a` is its area of effect's part (none for another object), `state` its
/// script state, whose event script is kept.
pub fn aoe_of(
    o: &paragon_core::world::state::object::Object,
    a: Option<&paragon_core::game::combat::aoe::AoeData>,
    place: &paragon_core::world::state::object::place::Place,
    state: &paragon_core::world::state::script_variables::ScriptState,
) -> Option<daolib_sys::save::SavedAoe> {
    let a = a?;
    Some(daolib_sys::save::SavedAoe {
        id: o.id,
        position: place.position.to_array(),
        orientation: place.saved_rotation(o, None).to_array(),
        event_script: state.script.clone(),
        tag: o.tag.clone(),
        row: a.row,
        shape: a.shape,
        radius: a.radius,
        width: a.width,
        length: a.length,
        creator: a.creator,
        duration_ms: a.duration_ms,
        duration_type: a.duration_type,
        linked: a.linked,
        ability: a.ability,
        flags: a.flags,
        stationary: a.stationary,
    })
}

/// An area of effect put back in `area` under its saved id, as its load (0x007E5060, the GFF4 part from 0x007E52C0)
/// reads it: the object's own fields (its place, turn, event script 16221 and tag), then its own fields as saved, which
/// core's `game::combat::aoe::read_fields` takes (its shape set again, its first heartbeat not to run, its tag its row's Label again).
/// No effect linked (+0x49C stays the constructor's -1, not saved); no owner (+0x118 is read only by the older format's
/// `LinkedToObject`). Nothing keeps who stood inside: the load's placement lists the creatures inside again while the
/// area is marked built from the tree, so none is sent ENTER (core's `save::game_load`).
pub fn restore_aoe(
    functions: &mut paragon_core::scripting::commands::Functions<'_>,
    area: u32,
    s: &daolib_sys::save::SavedAoe,
) -> u32 {
    let world = &mut *functions.game.world;
    let id = world.add_as(
        Some(s.id),
        ObjectType::AreaOfEffect,
        &s.tag,
        "",
        area,
        paragon_core::math::Vec3::from_array(s.position),
    );
    if let Some(o) = world.place_mut(id) {
        o.load_rotation(paragon_core::math::Quat::from_array(s.orientation));
    }
    if let Some(o) = world.script_state_mut(id) {
        o.script = s.event_script.clone();
    }
    let saved = paragon_core::game::combat::aoe::AoeData {
        row: s.row,
        shape: s.shape,
        radius: s.radius,
        width: s.width,
        length: s.length,
        creator: s.creator,
        duration_ms: s.duration_ms,
        duration_type: s.duration_type,
        linked: s.linked,
        ability: s.ability,
        flags: s.flags,
        stationary: s.stationary,
        ..Default::default()
    };
    paragon_core::game::combat::aoe::read_fields(functions.game.world, functions.game.tables(), id, saved);
    // Added to its area as the load builds it (slot 62, 0x007E60D0), its corners laid there.
    let facing = functions.game.world.place(id).map_or(0.0, |o| o.facing());
    if let Some(a) = functions.game.world.aoe_mut(id) {
        a.place_corners(paragon_core::math::Vec3::from_array(s.position), facing);
    }
    id
}

/// What the save tree kept of the area object `area`, put on the object made for it: its variables over the file's, and
/// its effects. Nothing for an area the world does not hold.
pub fn apply_area_state(world: &mut paragon_core::world::World, area: u32, vars: &[Var], effects: &[SavedEffect]) {
    if let Some(a) = world.script_state_mut(area) {
        set_vars(&mut a.locals, vars);
    }
    if let Some(listed) = world.effects_mut(area) {
        *listed = effects.iter().map(effect_of).collect();
        paragon_core::game::effects::visuals::make_loaded(listed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::savegame::SaveTree;
    use crate::save::savegame::tests_support::saved;
    use crate::save::savegame::tests_support::{aoe_world, saved_effect};
    use crate::vector::ToCore;
    use daolib_sys::save::{SavedCreature, SavedStore};
    use paragon_core::world::World;

    /// `CCAreaOfEffectObject::SaveToStruct` (0x007E4C70) writes the object's own fields first (`CCObject::SaveToStruct`
    /// 0x00697EE0 at 0x007E4C79): its id, place, turn, event script and tag.
    #[test]
    fn save_to_struct_0x007e4c70_writes_the_objects_own_fields() {
        let (w, id) = aoe_world(paragon_core::game::combat::aoe::AoeData::default());
        let (o, place) = (w.get(id).unwrap(), w.place(id).unwrap());
        let s = aoe_of(o, w.aoe(id), place, w.script_state(id).unwrap()).unwrap();
        assert_eq!(s.id, id);
        assert_eq!(s.position, [1.0, 2.0, 3.0]);
        assert_eq!(s.orientation, place.saved_rotation(o, None).to_array());
        assert_eq!((s.event_script.as_str(), s.tag.as_str()), ("plate", "t"));
    }

    /// 16603 (`SetInt32` at 0x007E4C8C): the row, +0x4CC.
    #[test]
    fn save_to_struct_0x007e4c70_writes_its_row() {
        let s = saved(paragon_core::game::combat::aoe::AoeData {
            row: 10,
            ..Default::default()
        });
        assert_eq!(s.row, 10);
    }

    /// 16604 (`SetUInt8` at 0x007E4CA7): the shape byte, +0x483.
    #[test]
    fn save_to_struct_0x007e4c70_writes_its_shape_byte() {
        for shape in [b'S', b'R', 0] {
            let s = saved(paragon_core::game::combat::aoe::AoeData {
                shape,
                ..Default::default()
            });
            assert_eq!(s.shape, shape);
        }
    }

    /// 16605-16607 (`SetFloat` at 0x007E4CBA, 0x007E4CCD, 0x007E4CE0): radius, width and length (+0x468, +0x46C, +0x470),
    /// each its own and unchanged.
    #[test]
    fn save_to_struct_0x007e4c70_writes_radius_width_and_length() {
        let s = saved(paragon_core::game::combat::aoe::AoeData {
            radius: 0.25,
            width: 1.5,
            length: 2.75,
            ..Default::default()
        });
        assert_eq!((s.radius, s.width, s.length), (0.25, 1.5, 2.75));
    }

    /// 16608 (`SetInt32` at 0x007E4CFB): the creator's id, +0x4AC; an invalid one is -1 as an Int32.
    #[test]
    fn save_to_struct_0x007e4c70_writes_its_creator() {
        for creator in [7, paragon_core::scripting::value::OBJECT_INVALID] {
            let s = saved(paragon_core::game::combat::aoe::AoeData {
                creator,
                ..Default::default()
            });
            assert_eq!(s.creator, creator);
        }
        let none = saved(paragon_core::game::combat::aoe::AoeData {
            creator: paragon_core::scripting::value::OBJECT_INVALID,
            ..Default::default()
        });
        assert_eq!(none.creator as i32, -1);
    }

    /// 16609 (`SetUInt32` at 0x007E4D16): the milliseconds left, +0x4B8, as the countdown left them.
    #[test]
    fn save_to_struct_0x007e4c70_writes_the_milliseconds_left() {
        let s = saved(paragon_core::game::combat::aoe::AoeData {
            duration_ms: 70,
            duration_type: paragon_core::game::effects::DURATION_TEMPORARY,
            ..Default::default()
        });
        assert_eq!(s.duration_ms, 70);
    }

    /// 16610 (`SetUInt8` at 0x007E4D29): the duration type, +0x4BC.
    #[test]
    fn save_to_struct_0x007e4c70_writes_its_duration_type() {
        let s = saved(paragon_core::game::combat::aoe::AoeData {
            duration_type: paragon_core::game::effects::DURATION_TEMPORARY,
            ..Default::default()
        });
        assert_eq!(s.duration_type, paragon_core::game::effects::DURATION_TEMPORARY);
    }

    /// 16611 (`SetUInt8` at 0x007E4D44): whether its placing at its owner is pending, +0x4C4.
    #[test]
    fn save_to_struct_0x007e4c70_writes_whether_its_placing_is_pending() {
        for linked in [true, false] {
            let s = saved(paragon_core::game::combat::aoe::AoeData {
                linked,
                ..Default::default()
            });
            assert_eq!(s.linked, linked);
        }
    }

    /// 16750 and 16751 (`SetInt32` at 0x007E4D57 and 0x007E4D6A): its ability (+0x4D4) and its flags (+0x4DC).
    #[test]
    fn save_to_struct_0x007e4c70_writes_its_ability_and_flags() {
        let s = saved(paragon_core::game::combat::aoe::AoeData {
            ability: 12,
            flags: 5,
            ..Default::default()
        });
        assert_eq!((s.ability, s.flags), (12, 5));
    }

    /// 16752 (`SetUInt8` at 0x007E4D95): whether it was applied at a location, +0x4A4.
    #[test]
    fn save_to_struct_0x007e4c70_writes_whether_it_is_stationary() {
        for stationary in [true, false] {
            let s = saved(paragon_core::game::combat::aoe::AoeData {
                stationary,
                ..Default::default()
            });
            assert_eq!(s.stationary, stationary);
        }
    }

    /// No write of 0x007E4C70 reads +0x118, +0x49C, +0x4D8 or the corners (+0x4C8): two areas of effect that differ
    /// only in owner, effect, first heartbeat and corners save the same.
    #[test]
    fn save_to_struct_0x007e4c70_writes_no_owner_effect_heartbeat_or_corners() {
        let one = saved(paragon_core::game::combat::aoe::AoeData {
            owner: 3,
            effect: 9,
            heartbeat_pending: true,
            ..Default::default()
        });
        let other = saved(paragon_core::game::combat::aoe::AoeData {
            owner: paragon_core::scripting::value::OBJECT_INVALID,
            effect: -1,
            heartbeat_pending: false,
            corners: [paragon_core::math::Vec2::new(1.0, 1.0); 4],
            ..Default::default()
        });
        assert_eq!(one, other);
    }

    /// The party-wide properties are the hero's record alone (SavegameHeroicPartyStatList 16352): Lyna/Slot_10's property 2001
    /// (index 1) reads 1589 from any creature in the game; read from the save and written back. Skipped without the save.
    #[test]
    fn the_party_wide_properties_come_from_the_heroes_record() {
        let Some(path) = daolib_sys::save::find_save("Lyna/Slot_10") else {
            return;
        };
        let save = paragon_data::savegame::open(&path).expect("save");
        let saved = save
            .hero
            .heroic_party_stats
            .iter()
            .find(|s| s.property == 1)
            .expect("index 1 (2001) in the hero's record");
        assert_eq!(saved.base, 1589.0);
        assert!(
            save.party.pool.iter().all(|m| m.heroic_party_stats.is_empty()),
            "no other record holds it"
        );
        let mut world = World::default();
        for s in &save.hero.heroic_party_stats {
            let saved = paragon_core::world::properties::property::SavedProperty {
                index: s.property,
                base: s.base,
                ..Default::default()
            };
            paragon_core::world::properties::save::restore_party_property(&mut world, &saved);
        }
        let party = paragon_core::world::properties::save::party_properties_saved(&world);
        assert!(party.iter().any(|p| p.index == 1 && p.base == 1589.0));
        // Written back by capture for the hero only.
        let again = crate::save::capture::game_record::capture(
            &world,
            None,
            &SaveTree::default(),
            &Default::default(),
            &|_, _| None,
        )
        .expect("capture");
        assert!(
            again
                .hero
                .heroic_party_stats
                .iter()
                .any(|s| s.property == 1 && s.base == 1589.0)
        );
        assert!(again.party.pool.iter().all(|m| m.heroic_party_stats.is_empty()));
    }

    fn file_trigger(tag: &str, kind: i32, at: [f32; 3]) -> crate::world::area::Trigger {
        crate::world::area::Trigger {
            placed: placed_of(
                tag.into(),
                tag.into(),
                at,
                [0.0, 0.0, 0.0, 1.0],
                true,
                SavedObject::Waypoint(SavedWaypoint::default()),
            ),
            kind,
            class: paragon_core::world::area::trigger_type_of(kind),
            script: String::new(),
            outline: Vec::new(),
            geometry: Vec::new(),
            reverb: String::new(),
            sounds: Vec::new(),
            music: Default::default(),
            saved_music: None,
        }
    }

    fn file_area() -> Area {
        let mut area = Area {
            triggers: vec![
                file_trigger("trig_first", -1, [1.0, 1.0, 0.0]),
                file_trigger("trig_third_door", -1, [30.0, -48.0, 0.0]),
                file_trigger("reverb_hall", 4, [0.0, 0.0, 0.0]),
            ],
            waypoints: vec![
                file_trigger("wp_kept", -1, [2.0, 2.0, 0.0]).placed,
                file_trigger("wp_gone", -1, [3.0, 3.0, 0.0]).placed,
            ],
            sounds: vec![daolib_sys::AreaSound {
                event: "file_sound".into(),
                ..Default::default()
            }],
            ..Area::default()
        };
        for p in area
            .waypoints
            .iter_mut()
            .chain(area.triggers.iter_mut().map(|t| &mut t.placed))
        {
            p.saved = None;
        }
        area
    }

    fn saved_trigger_of(tag: &str, at: [f32; 3]) -> SavedTrigger {
        SavedTrigger {
            tag: tag.into(),
            template: tag.into(),
            position: at,
            orientation: [0.0, 0.0, 0.0, 1.0],
            active: true,
            ..Default::default()
        }
    }

    fn tags(triggers: &[crate::world::area::Trigger]) -> Vec<&str> {
        triggers.iter().map(|t| t.placed.tag.as_str()).collect()
    }

    /// A one-shot trigger that destroyed itself before the save is not made again by its load (#433): the area's triggers
    /// are the save's alone (`CCArea::ReadTriggerList` 0x00687AC0: with a struct, 0x00687B10 `JZ 0x00687d1a` is not taken,
    /// and the save's branch leaves at 0x00687D15 `JMP 0x00687e98`, the .are's TriggerList unread).
    #[test]
    fn a_trigger_destroyed_before_the_save_stays_destroyed() {
        let mut area = file_area();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![saved_trigger_of("trig_first", [1.0, 1.0, 0.0])],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        assert_eq!(tags(&area.triggers), ["trig_first"]);
        assert!(area.triggers[0].placed.saved.is_some());
    }

    /// A saved area's creatures are the save's, keyed as the exe keys them (#438): a save made at importance 1, loaded at
    /// the default graphics detail, keeps its detail creatures (`CCArea::ReadCreatureList` 0x00683820), and one saved
    /// without a tag takes its TemplateResRef (`CCObject::LoadFromStruct` 0x00698ED0 at 0x00699377), never the tag of
    /// the file's creature of that template.
    #[test]
    fn a_saved_areas_creatures_are_the_saves_tagged_by_their_template() {
        let mut area = Area {
            creatures: vec![placed_of(
                "pre200cr_wolf".into(),
                "pre200cr_wolf_t11".into(),
                [0.0; 3],
                [0.0, 0.0, 0.0, 1.0],
                true,
                SavedObject::Waypoint(SavedWaypoint::default()),
            )],
            ..Area::default()
        };
        area.creatures[0].saved = None;
        let saved_creature = |template: &str, importance| SavedCreature {
            template: template.into(),
            importance,
            ..Default::default()
        };
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            min_creature_importance: Some(1),
            creatures: vec![
                saved_creature("pre200cr_wolf", 0),
                saved_creature("pre200cr_squirrel", 1),
            ],
            ..Default::default()
        };
        // GraphicsDetailLevel's default, the 3 `CClientOptions::CClientOptions` (0x005E7DD0) stores at 0x005EBE00.
        overlay_area(&mut area, &saved, 3);
        let kept: Vec<(&str, &str)> = area
            .creatures
            .iter()
            .map(|c| (c.tag.as_str(), c.template.as_str()))
            .collect();
        assert_eq!(
            kept,
            [
                ("pre200cr_wolf", "pre200cr_wolf"),
                ("pre200cr_squirrel", "pre200cr_squirrel")
            ]
        );
    }

    /// The waypoints are the save's, where it left them (`CCArea::ReadWaypointList` 0x0067DE40: the save's branch past
    /// 0x0067DE9C and 0x0067DEC7 `JZ 0x0067df9a`, ending 0x0067DF95 `JMP 0x0067e0aa`): one the save lacks is gone, one it
    /// moved is where it moved it.
    #[test]
    fn the_waypoints_are_the_saves() {
        let mut area = file_area();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            waypoints: vec![SavedWaypoint {
                id: 7,
                tag: "wp_kept".into(),
                position: [9.0, 9.0, 0.0],
                orientation: [0.0, 0.0, 0.0, 1.0],
                active: true,
                map_note: None,
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        let wps: Vec<(&str, Vec3)> = area.waypoints.iter().map(|w| (w.tag.as_str(), w.at)).collect();
        assert_eq!(wps, [("wp_kept", Vec3::new(9.0, 9.0, 0.0))]);
    }

    /// The file's area with two stores of the .are's StoreList, `store_a` and `store_b`.
    fn area_with_file_stores() -> Area {
        let store = |tag: &str| {
            let mut p = file_trigger(tag, -1, [0.0, 0.0, 0.0]).placed;
            p.saved = None;
            p
        };
        Area {
            stores: vec![store("store_a"), store("store_b")],
            ..file_area()
        }
    }

    /// `CCArea::ReadStoreList` (0x0067AC00): with a save struct holding SavegameAreaStores (16017, `PUSH 0x3e91` at
    /// 0x0067AC62) the stores are the save's alone, in its order (0x0067AD2C), and the .are's StoreList is never read
    /// (0x0067AD39 `JMP 0x0067ae2c`).
    #[test]
    fn read_store_list_0x0067ac00_a_saved_area_takes_the_saves_stores_alone() {
        let mut area = area_with_file_stores();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            stores: vec![
                SavedStore {
                    template: "store_b".into(),
                    tag: "store_b".into(),
                    position: [4.0, 5.0, 0.0],
                    ..Default::default()
                },
                SavedStore {
                    template: "store_c".into(),
                    tag: "store_c".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        let stores: Vec<(&str, Vec3, bool)> = area
            .stores
            .iter()
            .map(|s| (s.tag.as_str(), s.at, s.saved.is_some()))
            .collect();
        assert_eq!(
            stores,
            [
                ("store_b", Vec3::new(4.0, 5.0, 0.0), true),
                ("store_c", Vec3::ZERO, true)
            ]
        );
        // A stores field present but empty still takes the save's branch (the field's BlockRef is not null at 0x0067AC87,
        // the count 0 leaves at 0x0067AC9E `JBE 0x0067ae2c`): the area has no store, none of the .are's.
        let mut area = area_with_file_stores();
        let empty = daolib_sys::save::SavedArea {
            whole: true,
            ..Default::default()
        };
        overlay_area(&mut area, &empty, 1);
        assert!(area.stores.is_empty());
    }

    /// 0x0067AC00: a save struct without the stores field (0x0067AC87 `JZ 0x0067ad3e`; a save of Paragon's from before its
    /// lists were whole, which kept a count) reads the .are's StoreList: the file's stores stay, in their order.
    #[test]
    fn read_store_list_0x0067ac00_a_struct_without_the_field_reads_the_are_list() {
        let mut area = area_with_file_stores();
        let saved = daolib_sys::save::SavedArea {
            whole: false,
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        let tags: Vec<(&str, bool)> = area
            .stores
            .iter()
            .map(|s| (s.tag.as_str(), s.saved.is_some()))
            .collect();
        assert_eq!(tags, [("store_a", false), ("store_b", false)]);
    }

    /// A saved region comes back as its class makes it (16112, `PUSH 0x3ef0` at 0x00687C26 into `CCTrigger::Create`
    /// 0x0067A690's cases 3 to 5): a music region with its states and delays, a sounds region with its preset and sounds, each
    /// outline its saved points laid at its place (`CCTrigger::LoadFromStruct` 0x0079A7E0); and the area's sound objects are
    /// the save's (`CCArea::ReadSoundList` 0x0067DA40, 0x0067DAC7 `JZ 0x0067db8c` passing on the field and 0x0067DB87 `JMP
    /// 0x0067dc81` past the .are's).
    #[test]
    fn a_saved_region_keeps_its_kind_and_shape() {
        let mut area = file_area();
        let music = daolib_sys::save::SavedMusic {
            enter_state: 4,
            exit_state: 2,
            enter_delay_s: 1.5,
            exit_delay_s: 0.0,
        };
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![
                SavedTrigger {
                    trigger_type: Some(5),
                    geometry: vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
                    music: Some(music),
                    ..saved_trigger_of("", [10.0, 20.0, 0.0])
                },
                SavedTrigger {
                    trigger_type: Some(4),
                    reverb: Some("hall".into()),
                    sounds: vec![daolib_sys::save::SavedSound::default()],
                    ..saved_trigger_of("", [0.0, 0.0, 0.0])
                },
            ],
            sound_objects: vec![daolib_sys::save::SavedSound {
                event: "saved_sound".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        let (m, r) = (&area.triggers[0], &area.triggers[1]);
        assert_eq!((m.kind, m.saved_music), (5, Some(music)));
        assert_eq!(m.outline[0], Vec2::new(9.0, 19.0));
        assert_eq!((r.kind, r.reverb.as_str(), r.sounds.len()), (4, "hall", 1));
        assert_eq!(area.sounds[0].event, "saved_sound");
    }

    /// The file's reverb region (`reverb_hall`, preset "file_preset") and a whole save holding `region` in its place.
    fn reverb_region_loaded(region: SavedTrigger) -> crate::world::area::Trigger {
        let mut area = file_area();
        area.triggers[2].kind = paragon_core::world::area::REVERB_REGION;
        area.triggers[2].reverb = "file_preset".into();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![SavedTrigger {
                trigger_type: Some(paragon_core::world::area::REVERB_REGION),
                ..region
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        assert_eq!(area.triggers.len(), 1, "the save's region alone");
        area.triggers.remove(0)
    }

    /// `CCTriggerAudioReverb::LoadFromStruct` (0x0079A9D0) loads the plain trigger's struct first (`CCTrigger::LoadFromStruct`
    /// 0x0079A7E0, CALL at 0x0079AA01): a saved reverb region takes its tag, place, orientation, Active flag and points from
    /// the save.
    #[test]
    fn a_saved_reverb_region_takes_a_triggers_fields_from_its_struct() {
        let t = reverb_region_loaded(SavedTrigger {
            orientation: [0.0, 0.0, 1.0, 0.0],
            active: false,
            geometry: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
            reverb: Some("cave".into()),
            ..saved_trigger_of("reverb_hall", [5.0, 6.0, 0.0])
        });
        assert_eq!(t.kind, paragon_core::world::area::REVERB_REGION);
        assert_eq!(t.placed.tag, "reverb_hall");
        assert_eq!(t.placed.at, Vec3::new(5.0, 6.0, 0.0));
        assert!(!t.placed.active);
        assert_eq!(
            t.outline,
            [Vec2::new(5.0, 6.0), Vec2::new(7.0, 6.0), Vec2::new(5.0, 8.0)]
        );
    }

    /// Its preset (+0x510) is the struct's 16108 (GetStringById at 0x0079AA2D, assigned at 0x0079AA3E), not the file's.
    #[test]
    fn a_saved_reverb_regions_preset_is_the_saves() {
        let t = reverb_region_loaded(SavedTrigger {
            reverb: Some("cave".into()),
            ..saved_trigger_of("reverb_hall", [0.0, 0.0, 0.0])
        });
        assert_eq!(t.reverb, "cave");
    }

    /// A struct without 16108 leaves the preset empty, not the file's: GetStringById's default is L"" (0x00ADEF14, pushed at
    /// 0x0079AA06).
    #[test]
    fn a_saved_reverb_region_without_a_preset_has_none() {
        let t = reverb_region_loaded(saved_trigger_of("reverb_hall", [0.0, 0.0, 0.0]));
        assert_eq!(t.reverb, "");
    }

    /// The file's sounds region (`reverb_hall` at the origin, preset "file_preset", one sound "file_region_sound") and a
    /// whole save holding `region` in its place.
    fn sounds_region_loaded(region: SavedTrigger) -> crate::world::area::Trigger {
        use paragon_core::world::area::SOUNDS_REGION;
        let mut area = file_area();
        area.triggers[2].kind = SOUNDS_REGION;
        area.triggers[2].reverb = "file_preset".into();
        area.triggers[2].sounds = vec![daolib_sys::AreaSound {
            event: "file_region_sound".into(),
            ..Default::default()
        }];
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![SavedTrigger {
                trigger_type: Some(SOUNDS_REGION),
                ..region
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        assert_eq!(area.triggers.len(), 1, "the save's region alone");
        area.triggers.remove(0)
    }

    fn saved_sound(event: &str, at: [f32; 3]) -> daolib_sys::save::SavedSound {
        daolib_sys::save::SavedSound {
            event: event.into(),
            position: at,
            ..Default::default()
        }
    }

    /// `CCTriggerAudioVolume::LoadFromStruct` (0x0079AB40) first loads the reverb region's struct (CALL 0x0079A9D0 at
    /// 0x0079AB4E), which in turn loads the plain trigger's (0x0079A7E0): a saved sounds region takes its tag, place,
    /// Active flag and points from the save.
    #[test]
    fn a_saved_sounds_region_takes_a_triggers_fields_from_its_struct() {
        let t = sounds_region_loaded(SavedTrigger {
            active: false,
            geometry: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
            ..saved_trigger_of("sounds_room", [5.0, 6.0, 0.0])
        });
        assert_eq!(t.kind, paragon_core::world::area::SOUNDS_REGION);
        assert_eq!(t.placed.tag, "sounds_room");
        assert_eq!(t.placed.at, Vec3::new(5.0, 6.0, 0.0));
        assert!(!t.placed.active);
        assert_eq!(
            t.outline,
            [Vec2::new(5.0, 6.0), Vec2::new(7.0, 6.0), Vec2::new(5.0, 8.0)]
        );
    }

    /// Through the reverb load (0x0079A9D0), a sounds region's preset is the struct's 16108, not the file's. When the
    /// struct holds none, the preset is GetStringById's default L"" (0x00ADEF14).
    #[test]
    fn a_saved_sounds_regions_preset_is_the_saves_or_empty() {
        let t = sounds_region_loaded(SavedTrigger {
            reverb: Some("cave".into()),
            ..saved_trigger_of("sounds_room", [0.0, 0.0, 0.0])
        });
        assert_eq!(t.reverb, "cave");
        let t = sounds_region_loaded(saved_trigger_of("sounds_room", [0.0, 0.0, 0.0]));
        assert_eq!(t.reverb, "");
    }

    /// After the reverb load, the sound list is rebuilt from the save (CALL 0x0079A620 at 0x0079AB56). There is one
    /// object for each saved sound, in the saved order, and each is put at the region's position (SetPosition at
    /// 0x0079A708), not where the sound was saved. The file's sounds are not kept.
    #[test]
    fn a_saved_sounds_regions_sounds_are_the_saves_at_the_region() {
        let t = sounds_region_loaded(SavedTrigger {
            reverb: Some("cave".into()),
            sounds: vec![
                saved_sound("first", [1.0, 2.0, 3.0]),
                saved_sound("second", [7.0, 8.0, 9.0]),
            ],
            ..saved_trigger_of("sounds_room", [5.0, 6.0, 0.0])
        });
        let sounds: Vec<(&str, [f32; 3])> = t.sounds.iter().map(|s| (s.event.as_str(), s.at)).collect();
        assert_eq!(sounds, [("first", [5.0, 6.0, 0.0]), ("second", [5.0, 6.0, 0.0])]);
        assert_eq!(
            t.reverb, "cave",
            "the sound list's load leaves the preset the reverb's load set"
        );
    }

    /// A saved list with no sounds resizes the region's list to 0 (FixedArray Resize at 0x0079A67D): the region has no
    /// sounds, and the file's sounds are not kept.
    #[test]
    fn a_saved_sounds_region_with_no_sounds_has_none() {
        let t = sounds_region_loaded(saved_trigger_of("sounds_room", [0.0, 0.0, 0.0]));
        assert!(t.sounds.is_empty());
    }

    /// Only the sounds region's load reads the sound list: 0x0079AB40 is the one caller of 0x0079A620 (CALL at
    /// 0x0079AB56). A reverb region's struct loads through 0x0079A9D0 alone, which reads the preset (16108) and no 16111:
    /// it makes no sound objects, whatever list the struct holds, and still takes its preset.
    #[test]
    fn a_saved_reverb_region_loads_no_sound_list() {
        use paragon_core::world::area::REVERB_REGION;
        let mut area = file_area();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![SavedTrigger {
                trigger_type: Some(REVERB_REGION),
                reverb: Some("cave".into()),
                sounds: vec![saved_sound("stray", [1.0, 2.0, 3.0])],
                ..saved_trigger_of("reverb_room", [5.0, 6.0, 0.0])
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        assert_eq!(area.triggers.len(), 1, "the save's region alone");
        let t = &area.triggers[0];
        assert_eq!((t.kind, t.reverb.as_str()), (REVERB_REGION, "cave"));
        assert!(t.sounds.is_empty());
    }

    /// A save of Paragon's from before its lists were whole kept every trigger its script world had but no reverb or sounds
    /// region: the file's regions stand in, and a file trigger the save does not keep (destroyed) is not made again.
    #[test]
    fn an_older_save_of_paragons_keeps_the_file_regions_and_not_a_destroyed_trigger() {
        let mut area = file_area();
        let saved = daolib_sys::save::SavedArea {
            triggers: vec![saved_trigger_of("trig_first", [1.0, 1.0, 0.0])],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        assert_eq!(tags(&area.triggers), ["trig_first", "reverb_hall"]);
        assert_eq!(area.sounds[0].event, "file_sound");
    }

    /// A whole save holding one sounds region (class 4) with these sound objects, the region at `at`.
    fn area_with_sounds_region(at: [f32; 3], sounds: Vec<daolib_sys::save::SavedSound>) -> Area {
        let mut area = file_area();
        area.triggers[2].sounds = vec![daolib_sys::AreaSound {
            event: "file_region_sound".into(),
            ..Default::default()
        }];
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![SavedTrigger {
                trigger_type: Some(4),
                sounds,
                ..saved_trigger_of("reverb_hall", at)
            }],
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        area
    }

    fn sound_named(event: &str) -> daolib_sys::save::SavedSound {
        daolib_sys::save::SavedSound {
            event: event.into(),
            ..Default::default()
        }
    }

    /// Every entry of a sounds region's saved list (16111) becomes one of its sounds, in the saved order: the loop makes
    /// one object for each (0x0079A694 to 0x0079A73D), and none is dropped, since `CCSoundObject::LoadFromSaveStruct`
    /// 0x007C2BE0 always answers nonzero (0x007C2C28 `OR EBP,1`), so the delete at 0x0079A72C never runs.
    #[test]
    fn a_sounds_region_has_each_saved_sound_in_order() {
        let area = area_with_sounds_region([0.0; 3], vec![sound_named("a"), sound_named("b"), sound_named("c")]);
        let events: Vec<&str> = area.triggers[0].sounds.iter().map(|s| s.event.as_str()).collect();
        assert_eq!(events, ["a", "b", "c"]);
    }

    /// Each sound loaded with a sounds region is placed at the region's own position, not where the sound saved itself:
    /// `CCObject::SetPosition` 0x00695540 with the trigger's position (this+0x120, 0x0079A6FF) after the load.
    #[test]
    fn a_sounds_regions_sounds_are_put_at_the_region() {
        let sound = daolib_sys::save::SavedSound {
            position: [5.0, 6.0, 7.0],
            ..sound_named("a")
        };
        let area = area_with_sounds_region([10.0, 20.0, 3.0], vec![sound.clone(), sound]);
        let at: Vec<[f32; 3]> = area.triggers[0].sounds.iter().map(|s| s.at).collect();
        assert_eq!(at, [[10.0, 20.0, 3.0], [10.0, 20.0, 3.0]]);
    }

    /// Each sound keeps its saved object id (field 0x17, given to `CCSoundObjectPannable` 0x007C2B20 at 0x0079A6D6) and
    /// the fields its load reads (0x007C2BE0): tag, event, active flag, volume, pitch, fades, priority, occlusion.
    #[test]
    fn a_sounds_regions_sounds_keep_their_saved_id_and_fields() {
        let sound = daolib_sys::save::SavedSound {
            id: 0x7F00_0010,
            tag: "amb_drip".into(),
            event: "amb/drip".into(),
            orientation: [0.0, 0.0, 1.0, 0.0],
            active: false,
            volume: -6.0,
            pitch: 2.0,
            fade_in_ms: 300,
            fade_out_ms: 400,
            max_distance_mult: 1.5,
            cone_inside: 30.0,
            cone_outside: 90.0,
            cone_volume: -3.0,
            priority: 7,
            occludable: true,
            ..Default::default()
        };
        let area = area_with_sounds_region([0.0; 3], vec![sound]);
        let s = &area.triggers[0].sounds[0];
        assert_eq!(
            (s.id, s.tag.as_str(), s.event.as_str()),
            (0x7F00_0010, "amb_drip", "amb/drip")
        );
        assert_eq!(s.turn, [0.0, 0.0, 1.0, 0.0]);
        assert!(!s.active);
        assert_eq!((s.volume, s.pitch, s.fade_in_ms, s.fade_out_ms), (-6.0, 2.0, 300, 400));
        assert_eq!(
            (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume),
            (1.5, 30.0, 90.0, -3.0)
        );
        assert_eq!((s.priority, s.occludable), (7, true));
    }

    /// A sounds region saved with an empty list has no sounds: the list is resized to its count, 0 (0x0079A67D), and the
    /// loop is skipped (0x0079A686 `JBE`); the file's region's sounds do not stand in.
    #[test]
    fn a_sounds_region_saved_with_no_sounds_has_none() {
        let area = area_with_sounds_region([0.0; 3], Vec::new());
        assert_eq!(area.triggers[0].kind, 4);
        assert!(area.triggers[0].sounds.is_empty());
    }

    /// The file area (with its one sound object, "file_sound") loaded from a whole save holding these sound objects.
    fn area_with_saved_sounds(sounds: Vec<daolib_sys::save::SavedSound>) -> Area {
        let mut area = file_area();
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            sound_objects: sounds,
            ..Default::default()
        };
        overlay_area(&mut area, &saved, 1);
        area
    }

    /// A saved sound object sits at its own saved position (0x4207-0x4209 stored at +0x120..+0x128, 0x007C2CCD to
    /// 0x007C2D03), over what the object's base load gave it.
    #[test]
    fn a_saved_sound_object_sits_at_its_saved_position() {
        let at = |p| daolib_sys::save::SavedSound {
            position: p,
            ..sound_named("a")
        };
        let area = area_with_saved_sounds(vec![at([1.0, 2.0, 3.0]), at([-4.0, 5.5, 0.25])]);
        let at: Vec<[f32; 3]> = area.sounds.iter().map(|s| s.at).collect();
        assert_eq!(at, [[1.0, 2.0, 3.0], [-4.0, 5.5, 0.25]]);
    }

    /// A saved sound object's orientation is its four saved floats, w as saved (0x420A-0x420D at +0x130..+0x13C, 0x007C2D1E
    /// to 0x007C2D6F): nothing normalises or rebuilds it.
    #[test]
    fn a_saved_sound_objects_orientation_is_its_four_saved_floats() {
        let sound = daolib_sys::save::SavedSound {
            orientation: [0.1, 0.2, 0.3, 0.4],
            ..sound_named("a")
        };
        let area = area_with_saved_sounds(vec![sound]);
        assert_eq!(area.sounds[0].turn, [0.1, 0.2, 0.3, 0.4]);
    }

    /// A saved sound object's Active is the saved flag (0x4205 as a bool, 0x007C2C73 to 0x007C2C84), not reset by the load:
    /// one switched off stays off, one on stays on.
    #[test]
    fn a_saved_sound_objects_active_is_as_saved() {
        let active = |a| daolib_sys::save::SavedSound {
            active: a,
            ..sound_named("a")
        };
        let area = area_with_saved_sounds(vec![active(false), active(true)]);
        let flags: Vec<bool> = area.sounds.iter().map(|s| s.active).collect();
        assert_eq!(flags, [false, true]);
    }

    /// A saved sound object's tag (SoundTag 0x4204) and event (SoundName 0x4206) are the saved strings (0x007C2C2F to
    /// 0x007C2CA2), the two kept apart.
    #[test]
    fn a_saved_sound_objects_tag_and_event_are_as_saved() {
        let sound = daolib_sys::save::SavedSound {
            tag: "amb_fire".into(),
            ..sound_named("amb/fire_loop")
        };
        let area = area_with_saved_sounds(vec![sound]);
        let s = &area.sounds[0];
        assert_eq!((s.tag.as_str(), s.event.as_str()), ("amb_fire", "amb/fire_loop"));
    }

    /// A saved sound object keeps its volume and pitch (0x420E, 0x420F), its fades in ms (0x4210, 0x4211), its priority
    /// (0x4216) and whether it is occludable (0x4217), as saved (0x007C2D85 to 0x007C2E85), and its saved object id.
    #[test]
    fn a_saved_sound_object_keeps_its_saved_playback_fields() {
        let sound = daolib_sys::save::SavedSound {
            id: 0x7F00_0020,
            volume: -12.0,
            pitch: 0.5,
            fade_in_ms: 250,
            fade_out_ms: 1000,
            priority: 3,
            occludable: true,
            ..sound_named("a")
        };
        let area = area_with_saved_sounds(vec![sound]);
        let s = &area.sounds[0];
        assert_eq!(s.id, 0x7F00_0020);
        assert_eq!(
            (s.volume, s.pitch, s.fade_in_ms, s.fade_out_ms),
            (-12.0, 0.5, 250, 1000)
        );
        assert_eq!((s.priority, s.occludable), (3, true));
    }

    /// The four optional fields (MaxDistanceMult, ConeInside, ConeOutside, ConeVolume: 0x4212-0x4215) are read from the save
    /// with no check of whether it holds them (0x007C2DF1 to 0x007C2E47), so all four count as present (bits 0 to 3), zeros
    /// too.
    #[test]
    fn a_saved_sound_objects_cone_fields_are_always_taken() {
        let sound = daolib_sys::save::SavedSound {
            max_distance_mult: 2.0,
            cone_inside: 45.0,
            cone_outside: 0.0,
            cone_volume: -9.0,
            ..sound_named("a")
        };
        let area = area_with_saved_sounds(vec![sound]);
        let s = &area.sounds[0];
        assert_eq!(
            (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume),
            (2.0, 45.0, 0.0, -9.0)
        );
        assert_eq!(s.present, 0x0F);
    }

    /// The load never fails (its answer ORed with 1, 0x007C2C28): every saved sound object is made, in the saved order.
    #[test]
    fn every_saved_sound_object_is_made_in_order() {
        let area = area_with_saved_sounds(vec![sound_named("a"), sound_named("b"), sound_named("c")]);
        let events: Vec<&str> = area.sounds.iter().map(|s| s.event.as_str()).collect();
        assert_eq!(events, ["a", "b", "c"]);
    }

    /// An area with a saved struct takes its sound objects from the save alone, an empty list too (`CCArea::ReadSoundList`
    /// 0x0067DA40: 0x0067DAC7 passes on the field and 0x0067DB87 jumps past the .are's SoundList): the file's do not stand in.
    #[test]
    fn a_whole_save_with_no_sound_objects_has_none() {
        let area = area_with_saved_sounds(Vec::new());
        assert!(area.sounds.is_empty());
    }

    /// What a save keeps of a trigger its object does not hold comes back from its own save: the class and the points survive
    /// a capture and a load (capture.rs `area_of`, `overlay_area`; 16112 and 16101).
    #[test]
    fn a_regions_shape_survives_a_save_of_paragons() {
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            ObjectType::Area,
            "area",
            "area",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let id = world.add(
            ObjectType::Trigger,
            "music",
            "",
            area,
            Vec3::new(10.0, 20.0, 0.0).core(),
        );
        let shape = crate::world::area::TriggerShape {
            trigger_type: 5,
            geometry: vec![[-1.0, -1.0, 0.5], [1.0, -1.0, 0.5], [0.0, 1.0, 0.5]],
        };
        let fixtures = crate::world::area::Fixtures {
            areas: [area].into(),
            triggers: [(id, shape.clone())].into(),
        };
        let saved = crate::save::capture::area_record::area_of(&world, area, &fixtures, &|_, _| None).expect("area");
        assert!(saved.whole);
        let mut again = Area::default();
        overlay_area(&mut again, &saved, 1);
        let t = &again.triggers[0];
        assert_eq!((t.kind, &t.geometry), (5, &shape.geometry));
        assert_eq!(t.outline[0], Vec2::new(9.0, 19.0));
    }

    /// The saved effects `ids` with the priorities `priorities`, read back onto a new area as the load does it, the
    /// effects at load time 100.
    fn read_effect_list(ids: &[i32], priorities: &[i32]) -> (World, u32) {
        let saved: Vec<SavedEffect> = ids
            .iter()
            .zip(priorities)
            .map(|(&id, &priority)| SavedEffect {
                id,
                priority,
                ..saved_effect()
            })
            .collect();
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "area", "area", module, paragon_core::math::Vec3::ZERO);
        apply_area_state(&mut world, area, &[], &saved);
        (world, area)
    }

    /// `EffectList::ReadFromSave` (0x00A64B10): each element of the save's list (0x40EF) is one effect on the holder's
    /// list, in the save's order (index 0 up to the count, 0x00A64B80..0x00A64BFC; `AddEffect` 0x00A64900 pushes it last).
    #[test]
    fn effect_list_read_from_save_lists_every_saved_effect_in_order() {
        let (world, area) = read_effect_list(&[3, 1, 2], &[1, 1, 1]);
        let ids: Vec<i32> = world
            .effects(area)
            .unwrap()
            .with_invalid()
            .iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(ids, [3, 1, 2]);
    }

    /// Each listed effect is filled by `CGameEffect::ReadFromSave` (0x00A64BDE): its id is the save's, and its fields
    /// come back as they were saved.
    #[test]
    fn effect_list_read_from_save_fills_each_effect_from_its_saved_struct() {
        let (world, area) = read_effect_list(&[41], &[981]);
        let e = &world.effects(area).unwrap().with_invalid()[0];
        assert_eq!(
            (e.id, e.kind, e.duration_type),
            (41, 1014, paragon_core::game::effects::DURATION_TEMPORARY)
        );
        assert_eq!((e.creator, e.ability, e.flags), (77, 10_001, 0x30));
        assert_eq!((e.animation, e.priority), (148, 981));
        assert_eq!(e.script.ints(), [7, 8]);
        assert_eq!(e.engine.ints(), [1, 2, 3]);
    }

    /// The loop only reads and lists (0x00A64BDE, 0x00A64BE6): an effect read back is not applied, and comes back valid
    /// (+0x48 left 0), so it can be the list's top.
    #[test]
    fn effect_list_read_from_save_lists_the_effects_valid_and_unapplied() {
        let (world, area) = read_effect_list(&[41], &[981]);
        let o = world.effects(area).unwrap();
        let e = &o.with_invalid()[0];
        assert!(!e.invalid && !e.top_skipped);
        assert_eq!(
            e.engine.flags(),
            [1],
            "its engine flags are the save's, none set by an apply"
        );
        assert_eq!(
            paragon_core::game::effects::animation::top_animation_effect(o).map(|e| e.id),
            Some(41)
        );
    }

    /// The top after the read is the one `AddEffect` (0x00A64900) leaves adding each in order: the highest priority above
    /// 0, the latest of equals (`JG` at 0x00A6493A: a new effect takes the top at a priority no lower).
    #[test]
    fn effect_list_read_from_save_leaves_the_latest_highest_priority_on_top() {
        let (world, area) = read_effect_list(&[1, 2, 3, 4], &[5, 9, 9, 3]);
        let o = world.effects(area).unwrap();
        assert_eq!(
            paragon_core::game::effects::animation::top_animation_effect(o).map(|e| e.id),
            Some(3)
        );
        let (world, area) = read_effect_list(&[1, 2], &[0, 0]);
        let o = world.effects(area).unwrap();
        assert_eq!(
            paragon_core::game::effects::animation::top_animation_effect(o).map(|e| e.id),
            None,
            "no top at priority 0"
        );
    }

    /// A save with no effects gives the holder none (`JZ` 0x00A64B71, `JBE` 0x00A64B88).
    #[test]
    fn effect_list_read_from_save_an_empty_list_gives_no_effects() {
        let (world, area) = read_effect_list(&[], &[]);
        assert!(world.effects(area).unwrap().with_invalid().is_empty());
    }
}
