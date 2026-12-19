//! Build and retain the rules objects of an area in load order.

use super::creatures::make_creatures;
use super::drawing::{AreaDrawn, Finish};
use super::placeables::make_placeables;
use crate::save::savegame::{SavedObject, area_overlay, saved_objects};
use crate::scripting::ScriptCache;
use crate::scripting::install_data::with_install_data;
use crate::scripting::performer::play_rows::LoopingRows;
use crate::vector::ToCore;
use crate::world::area::{Area, Fixtures, KeptArea, KeptAreas, Placed, Trigger, TriggerShape};
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::world::area as core_area;
use paragon_core::world::state::object::ObjectType;
use std::sync::Arc;

/// What an area's load made of its objects ([`make_area_contents`]).
pub(super) struct MadeObjects {
    triggers: std::collections::HashMap<u32, TriggerShape>,
    pub(super) outlines: Vec<(u32, Vec<paragon_core::math::Vec2>)>,
    /// The sound objects of the area: its own sound list first, followed by its Type 4 sound regions' sounds
    /// (`CCTriggerAudioVolume::SetLocation` 0x0079B7D0 -> `CCSoundObject::AddToArea` 0x007C3110), matching the order
    /// `Ambience` builds its objects.
    pub(super) sounds: Vec<u32>,
    pub(super) placeables: usize,
    pub(super) creatures: usize,
    pub(super) drawn: usize,
    /// Each restored creature's row it was saved looping, by object: kept until it is drawn (`LoopingRows`).
    pub(super) looping: Vec<(u32, i32)>,
}

/// The area as an object of the script world (`CCArea::CCArea`, made by `CSAreaList::LoadAreas` 0x006FABB0 under the id
/// the save tree's struct holds, else the one its entry of the list holds, else a new one: core's `area_id_asked`): its
/// file's whole VarTable (AREA_PARTY_CAMP, PARTY_PICKER_ENABLED, ...), then what the save tree kept of it over those,
/// and its explored map ([`super::explored::load_explored_map`]).
pub(super) fn make_area_object(world: &mut paragon_core::world::World, area: &Area) -> u32 {
    let asked = paragon_core::world::transition::area_id_asked(world, &area.tag, area.saved_id); // 0x006FAC4F, 0x006FACD1
    let id = core_area::add_area_object(
        world,
        asked,
        &area.tag,
        &area.script,
        area.declared_locals(),
        area.name_strref.map(|s| s as i32),
    );
    if let Some(text) = &area.name_text
        && let Some(o) = world.get_mut(id)
    {
        o.name.text = Some(text.clone());
    }
    // Its file's EventScripts, fresh or restored (`CCArea::ReadFromSave` 0x006882C0, before its waypoints).
    world.read_instance_reactions(id, &area.reactions);
    // Built from a struct of the save tree under its saved id: its triggers and areas of effect raise no ENTER or EXIT
    // until the party is placed (`CCArea::Load` 0x0068B1B0, the word set at 0x0068B36D).
    // The rooms the party had seen in it (field 0x3E92, read by `CCArea::Load` 0x0068B1B0).
    if area.saved_id.is_some() {
        world.save_marks_mut().area_built_from_tree(id);
        world.restore_rooms_ever_seen(id, area.saved_rooms_seen.clone());
    }
    // The area's minimum creature importance (+0x23C), which its save writes (`CCArea::WriteToSave` 0x00683C80).
    if let Some(min) = area.min_importance {
        world.set_min_importance(id, min);
    }
    // What the save tree kept of the area object itself: its variables and effects, over the file's.
    if let Some((vars, effects)) = &area.saved_state {
        area_overlay::apply_area_state(world, id, vars, effects);
    }
    // Its explored map, the save tree's bits and its linked areas' in it (0x0068BACF to 0x0068BDC0).
    super::explored::load_explored_map(world, id, area);
    id
}

/// An area's load kept: its triggers' shapes for the saves, its file for its showing and its audio ([`KeptAreas`]), and
/// its restored creatures' saved looping rows until they are drawn.
pub(super) fn keep_area(
    In((area_object, area, made)): In<(u32, Area, MadeObjects)>,
    mut looping: ResMut<LoopingRows>,
    mut fixtures: ResMut<Fixtures>,
    mut kept: ResMut<KeptAreas>,
) {
    for (object, row) in made.looping {
        looping.0.keep(object, row);
    }
    fixtures.areas.insert(area_object);
    fixtures.triggers.extend(made.triggers);
    kept.0.insert(
        area_object,
        KeptArea {
            area,
            outlines: made.outlines,
            sounds: made.sounds,
        },
    );
}

/// Shared read-only context passed while populating an area's objects.
pub(super) struct ContentsEnv<'a> {
    pub(super) install: &'a Arc<Index>,
    pub(super) script_cache: &'a ScriptCache,
    pub(super) area_object: u32,
}

/// Applies a saved object's state over `id` inside the install's data context.
fn apply_saved_data(world: &mut paragon_core::world::World, install: &Arc<Index>, id: u32, saved: &SavedObject) {
    with_install_data(world, install, |f| saved_objects::apply_saved(f, id, saved, None));
}

/// Loads a template's script and declared locals when `file` exists.
fn template_locals(install: &Index, file: &str) -> Option<core_area::TemplateLocals> {
    paragon_data::templates::template_script(install, file).map(|tt| core_area::TemplateLocals {
        script: tt.script,
        locals: tt.locals,
    })
}

/// Registers a waiting placeable or creature in `area_object` with its initial activity.
pub(super) fn add_placed_waiting(
    world: &mut paragon_core::world::World,
    area_object: u32,
    kind: ObjectType,
    placed: &Placed,
) -> u32 {
    let object = world.add_waiting(
        placed.saved.as_ref().map(SavedObject::id),
        kind,
        &placed.tag,
        &placed.template,
        area_object,
        placed.at.core(),
    );
    world.set_loaded_active(object, placed.active);
    object
}

/// An area's objects as its load makes them (`CCArea::Load` 0x0068B1B0, `CCArea::ReadFromSave` 0x006882C0), in its
/// order: waypoints, placeables, triggers, creatures, stores, then the areas of effect the save tree kept. `drawn` is
/// the drawing of the area where it is the one shown ([`super::drawing::draw`]), which is given what each object is after
/// ([`Finish`]); an area of the list in memory not shown has its objects made alone, as the engine builds every area of
/// a list at its load (`CSAreaList::LoadAreas` 0x006FABB0), and `draw_made` draws them when the party enters it.
/// `models` is each placeable's model ([`super::placeables::placeable_models`]).
pub(super) fn make_area_contents(
    world: &mut paragon_core::world::World,
    env: &ContentsEnv<'_>,
    area: &Area,
    creature_looks: &[Option<paragon_assets::Look>],
    models: &[Option<String>],
    drawn: Option<&AreaDrawn>,
) -> (MadeObjects, Vec<Finish>) {
    let mut made = MadeObjects {
        triggers: Default::default(),
        outlines: Vec::new(),
        sounds: Vec::new(),
        placeables: 0,
        creatures: 0,
        drawn: drawn.map_or(0, |d| d.drawn),
        looping: Vec::new(),
    };
    let mut finish = Vec::new();
    make_waypoints(world, env, &area.waypoints);
    made.placeables = make_placeables(
        world,
        env,
        &area.placeables,
        models,
        area.saved_file.as_ref(),
        drawn,
        &mut finish,
    );
    let region_sounds = make_triggers(world, env, &area.triggers, &mut made);
    info!("area {}: {} script triggers", area.tag, made.outlines.len());
    make_creatures(
        world,
        env,
        &area.creatures,
        creature_looks,
        drawn,
        &mut made,
        &mut finish,
    );
    made.sounds = make_sounds(world, env.area_object, &area.sounds);
    made.sounds.extend(region_sounds);
    make_stores(world, env, &area.tag, &area.stores);
    // The areas of effect the save tree kept (#322): put back under their ids, so the effects that made them still
    // name them; the creatures inside cross into them again (savegame::restore_aoe).
    for saved in &area.saved_aoes {
        with_install_data(world, env.install, |f| {
            area_overlay::restore_aoe(f, env.area_object, saved)
        });
    }
    (made, finish)
}

/// The waypoints, objects the scripts find by tag (a transition's destination, a patrol's).
fn make_waypoints(world: &mut paragon_core::world::World, env: &ContentsEnv<'_>, waypoints: &[Placed]) {
    for wp in waypoints {
        let id = core_area::add_waypoint(
            world,
            env.area_object,
            wp.saved.as_ref().map(SavedObject::id),
            &wp.tag,
            &wp.template,
            wp.at.core(),
            wp.active,
            wp.turn.core(),
        );
        // The rest of CCObject's reader over the instance (`CCWayPoint::Load` 0x007C4520 calls `CCObject::ReadFields`
        // 0x0069AAD0): EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the reaction block,
        // GroupId, AILevel and Conversation, each only where the instance has it.
        world.read_instance_reactions(id, &wp.instance_reactions());
        // Its map note, which the area map shows while it is enabled (CCWayPoint load, exe 0x007C4522).
        crate::ui::fog::set_map_note(world.waypoint_mut(id), wp.map_note);
        if let Some(saved) = &wp.saved {
            apply_saved_data(world, env.install, id, saved);
        }
    }
}

/// The area's placeables: inactive too, hidden (`show_active`), as creatures are: a script wakes them with
/// Triggers after waypoints and placeables (`CCArea::ReadFromSave` 0x006882C0: waypoints 0x00688533, placeables
/// 0x0068867F, triggers 0x00688688, creatures 0x00688691, sounds 0x0068869A, stores 0x006886A3, areas of effect
/// 0x006886AC), so that the new ids each trigger takes come in the same order. Every trigger is an object of the area,
/// the reverb and sounds regions (3, 4) too (`CCArea::ReadTriggerList` 0x00687AC0); only those placed from a template
/// and music regions (kind 5) go on `made.outlines` (`CCTrigger::SetLocation` 0x0079B6B0).
fn make_triggers(
    world: &mut paragon_core::world::World,
    env: &ContentsEnv<'_>,
    triggers: &[Trigger],
    made: &mut MadeObjects,
) -> Vec<u32> {
    let install = env.install;
    let mut region_sounds = Vec::new();
    for t in triggers {
        // Its template where it names one, whatever its class (`CCTrigger::Load` 0x0079A1D0 loads the TemplateResRef
        // read); a region names none in the files (paragon-formats' area survey), so it is looked for in no other.
        let region = (core_area::REVERB_REGION..=core_area::MUSIC_REGION).contains(&t.kind);
        let utt = (!region).then(|| format!("{}.utt", t.placed.template));
        let id = core_area::add_trigger(
            world,
            env.area_object,
            core_area::TriggerObject {
                restored: t.placed.saved.is_some(),
                class: t.class,
                tag: &t.placed.tag,
                template: &t.placed.template,
                at: t.placed.at.core(),
                active: t.placed.active,
                template_locals: utt.as_deref().and_then(|u| template_locals(install, u)),
                region_script: &t.script,
                reactions: &t.placed.instance_reactions(),
                music: (t.kind == core_area::MUSIC_REGION).then(|| t.music_volume()),
            },
            // `CCTrigger::ReadFields` (0x007993C0) over its template, which a scripted trigger has.
            |read| {
                if let Some(u) = &utt {
                    paragon_data::fields::with_template_fields(install, u, read);
                }
            },
        );
        // Its orientation as placed or saved (the common read 0x00698ED0), which a save writes back.
        if let Some(o) = world.place_mut(id) {
            o.load_rotation(t.placed.turn.core());
        }
        if let Some(saved) = &t.placed.saved {
            apply_saved_data(world, install, id, saved);
        }
        // `CCTriggerAudioVolume::SetLocation` (0x0079B7D0) calls `CCSoundObject::AddToArea` (0x007C3110) on each
        // pannable sound object read by `ReadSoundList` (0x0079A000) / `LoadSoundListFromSave` (0x0079A620),
        // positioned at the trigger's origin so `ActivateSoundByTag`, `PlaySoundObject`, `StopSoundObject`, and
        // `GetObjectByTag` reach them.
        if t.kind == core_area::SOUNDS_REGION {
            for s in &t.sounds {
                let sound_id = core_area::add_sound(
                    world,
                    env.area_object,
                    core_area::SoundObject {
                        id: (s.id != 0).then_some(s.id),
                        tag: &s.tag,
                        at: t.placed.at.core(),
                        turn: paragon_core::math::Quat::from_array(s.turn),
                        active: s.active,
                    },
                );
                region_sounds.push(sound_id);
            }
        }
        if core_area::on_area_trigger_list(t.kind) && t.outline.len() >= 3 {
            made.outlines.push((id, t.outline.clone()));
        }
        made.triggers.insert(id, t.shape());
    }
    region_sounds
}

/// The sound objects of the area's own list (`CCArea::ReadSoundList` 0x0067DA40), objects of the area under the ids
/// they were read with, which the scripts' sound commands reach and the audio host follows (`ambience.rs`). Type 4
/// sound region objects (`CCSoundObjectPannable`) are added beside their trigger in [`make_triggers`]
/// (`CCTriggerAudioVolume::SetLocation` 0x0079B7D0 -> `CCSoundObject::AddToArea` 0x007C3110).
fn make_sounds(
    world: &mut paragon_core::world::World,
    area_object: u32,
    sounds: &[paragon_assets::AreaSound],
) -> Vec<u32> {
    sounds
        .iter()
        .map(|s| {
            core_area::add_sound(
                world,
                area_object,
                core_area::SoundObject {
                    // An entry without an ObjectId (0) takes a new one, as the exe's -1 does (`CGameObject`'s
                    // constructor).
                    id: (s.id != 0).then_some(s.id),
                    tag: &s.tag,
                    at: paragon_core::math::Vec3::from_array(s.at),
                    turn: paragon_core::math::Quat::from_array(s.turn),
                    active: s.active,
                },
            )
        })
        .collect()
}

/// The stores (#148): objects the merchants' plots find by tag (`store_` and the merchant's), each loaded by core's
/// store load from its template and, for one a save kept (#154), the save. A store reads no ObjectID from a save: it
/// gets a new id at each load (SAVES.md). One whose template does not load is not placed, its id spent (`add_store`,
/// `CCArea::ReadStoreList` 0x0067AC00).
fn make_stores(world: &mut paragon_core::world::World, env: &ContentsEnv<'_>, area_tag: &str, stores: &[Placed]) {
    let (install, area_object) = (env.install, env.area_object);
    for st in stores {
        let utm = format!("{}.utm", st.template);
        let Some(id) = core_area::add_store(
            world,
            area_object,
            &st.tag,
            &st.template,
            st.at.core(),
            st.active,
            template_locals(install, &utm),
            |read| {
                paragon_data::fields::with_template_fields(install, &utm, read);
            },
        ) else {
            continue;
        };
        // Its orientation as placed or saved (`CCObject::ReadFields` 0x0069AAD0 / `LoadFromStruct` 0x00698ED0).
        if let Some(o) = world.place_mut(id) {
            o.load_rotation(st.turn.core());
        }
        // The rest of CCObject's reader over the instance (`Store::ReadFields` 0x007EBDD0, slot +0x5C at 0x007EB94E,
        // calls `CCObject::ReadFields` 0x0069AAD0): EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the
        // listeners, the reaction block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.read_instance_reactions(id, &st.instance_reactions());
        if let Some(saved) = &st.saved {
            apply_saved_data(world, install, id, saved);
        } else {
            // The area's own struct for the store over its template's (`Store::LoadFromAreaStruct` 0x007EB7F0, flags 2).
            let template = paragon_data::templates::store_template(install, &st.template);
            let instance = st.store.clone().unwrap_or_default();
            with_install_data(world, install, |f| {
                paragon_core::game::store::load::load(
                    &mut f.game,
                    id,
                    template.as_ref(),
                    paragon_core::game::store::load::Source::Area(&instance),
                )
            });
        }
    }
    if !stores.is_empty() {
        info!("area {area_tag}: {} stores", stores.len());
    }
}
