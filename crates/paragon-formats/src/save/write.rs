//! Writing a saved game (`.das`, GFF4 type `SAVE`) and its metadata (`.das.met`, GFF4 type `SVMT`).
//!
//! Sources: DAOLib's `SavegameWrite.cpp`, `SavegameBlank.cpp`, `SaveMeta.cpp`, `generated/SaveTemplates.h` and
//! `generated/SaveMetaTemplates.h`, and the engine's own save writer (`dev/SAVE_WRITER.md`).
//!
//! # Layout
//!
//! A `.das` file is a GFF4 V4.0 PC file of type `"SAVE"` version `"V1.1"` with the engine's 78 struct templates and
//! 700 fields, followed by a closing `0xFFFF_FFFF` word and then the data block starting with the top struct (template
//! 0). A `.das.met` file is a GFF4 V4.0 PC file of type `"SVMT"` version `"V1.1"` with 1 struct template and 12 fields
//! and no closing `0xFFFF_FFFF` word (data starts at offset `0xBC`).
//!
//! Every `Option` field whose reader checks `IsFieldUnset` (every byte of the slot `0xFF`) is written as `0xFF` bytes
//! when `None` so that [`Save::parse`] reads it back as `None`.

mod area;
mod builder;
mod campaign;
mod creature;
mod effects;
mod events;
mod item;
mod overlay;
mod party;
mod story;
mod templates;

pub use overlay::{Written, write_original};

#[cfg(test)]
mod tests;

use super::meta::{ADD_IN_LANGUAGES, Meta, SavedAddIn};
use super::{Save, labels as l};
use area::write_area;
use builder::{Builder, Node};
use campaign::write_campaign;
use creature::write_creature;
use events::write_events;
use party::write_party;
use story::write_story;
use templates::{META_FIELDS, META_TEMPLATES, SAVE_FIELDS, SAVE_TEMPLATES, TMPL_ARE1};

/// The game build number written into a blank save (`1.05.13263`), above `IsSupportedVersion`'s minimum of 8183.
pub const DEFAULT_BUILD_NUMBER: i32 = 13263;
/// The internal save version written into a blank save (`SaveVersionInternal`), required to be `>= 0`.
pub const DEFAULT_SAVE_VERSION: i32 = 1;

/// Builds a blank `.das` save matching DAOLib's `savegame::Blank()`: all 78 templates, a blank top struct, and `VERS`
/// set to [`DEFAULT_BUILD_NUMBER`] and [`DEFAULT_SAVE_VERSION`].
pub fn blank() -> Vec<u8> {
    let mut b = Builder::new(*b"SAVE", &SAVE_TEMPLATES, &SAVE_FIELDS, true);
    let top = b.new_struct(0);
    if let Some(vers) = b.inline_child(top, l::VERSION) {
        b.put_i32(vers, l::BUILD_NUMBER, DEFAULT_BUILD_NUMBER);
        b.put_i32(vers, l::SAVE_VERSION, DEFAULT_SAVE_VERSION);
    }
    b.finish()
}

/// Builds a blank `.das.met` metadata file matching DAOLib's `SaveMeta::Blank()`: the `SVMT` template with
/// `modules = "single player;"` and `module_overrides = "SP;"`, and all other fields empty or `0`.
pub fn blank_metadata() -> Vec<u8> {
    let meta = Meta {
        modules: "single player;".to_owned(),
        module_overrides: "SP;".to_owned(),
        ..Meta::default()
    };
    write_metadata(&meta)
}

/// Writes a `.das.met` GFF4 metadata file (`SVMT` `V1.1`) from `meta`.
pub fn write_metadata(meta: &Meta) -> Vec<u8> {
    let mut b = Builder::new(*b"SVMT", &META_TEMPLATES, &META_FIELDS, false);
    let root = b.new_struct(0);
    b.put_str(root, l::META_STORY, &meta.story);
    b.put_str(root, l::META_AREA, &meta.area);
    b.put_i32(root, l::META_TIME_PLAYED, meta.seconds_played);
    b.put_i32(root, l::META_LEVEL, meta.level);
    b.put_i32(root, l::META_CLASS, meta.class);
    b.put_i32(root, l::META_GENDER, meta.gender);
    b.put_i32(root, l::META_RACE, meta.race);
    b.put_i32(root, l::META_BACKGROUND, meta.background);
    b.put_str(root, l::META_CHARACTER, &meta.character);
    b.put_str(root, l::META_NAME, &meta.name);
    b.put_str(root, l::META_MODULES, &meta.modules);
    b.put_str(root, l::META_MODULE_OVERRIDES, &meta.module_overrides);
    b.finish()
}

/// Writes a `.das` GFF4 saved game (`SAVE` `V1.1`) from `save` using the engine's 78 templates.
pub fn write_save(save: &Save) -> Vec<u8> {
    let mut b = Builder::new(*b"SAVE", &SAVE_TEMPLATES, &SAVE_FIELDS, true);
    let top = b.new_struct(0);
    write_top(&mut b, top, save);
    b.finish()
}

fn write_top(b: &mut Builder, top: Node, save: &Save) {
    if let Some(camp) = b.inline_child(top, l::CAMPAIGN) {
        write_campaign(b, camp, &save.campaign);
    }
    b.write_generic_list(top, l::AREA_LIST, &save.areas, |_| TMPL_ARE1, write_area);
    if let Some(plyr) = b.inline_child(top, l::PLAYERCHAR) {
        if let Some(hero) = &save.hero
            && let Some(h) = b.alloc_ref_child(plyr, l::PLAYER_CHAR)
        {
            write_creature(b, h, hero);
        }
        if let Some(zoom) = save.map_zoom {
            b.put_f32(plyr, l::MAP_ZOOM, zoom);
        }
        if let Some(legend) = save.map_legend {
            b.put_bool(plyr, l::MAP_LEGEND, legend);
        }
        b.put_i32(plyr, l::TIME_PLAYED, save.seconds_played);
    }
    if let Some(party) = &save.party
        && let Some(prty) = b.inline_child(top, l::PARTY_LIST)
    {
        write_party(b, prty, party);
    }
    if let Some(vers) = b.inline_child(top, l::VERSION) {
        b.put_bool(vers, l::CHEAT_USED, save.version.cheat_used);
        b.put_i32(vers, l::BUILD_NUMBER, save.version.build);
        b.put_i32(vers, l::SAVE_VERSION, save.version.save_version);
    }
    if let Some(gmst) = b.inline_child(top, l::GAME_STATE) {
        b.put_opt_unset_i32(gmst, l::EFFECT_STARTING_ID, save.next_effect_id);
        if let Some(aims) = b.inline_child(gmst, l::AI_MASTER) {
            write_events(b, aims, &save.events);
        }
        if let Some(timer) = b.inline_child(gmst, l::WORLD_TIMER) {
            b.put_i32(timer, l::WORLD_DAY, save.world_timer.0);
            b.put_i32(timer, l::WORLD_TIME, save.world_timer.1);
        }
    }
    write_add_ins(b, top, &save.add_ins);
    if let Some(ssf) = b.inline_child(top, l::STORY_SO_FAR)
        && let Some(story) = &save.story
    {
        write_story(b, ssf, story);
    }
    let pool_nodes = b.alloc_struct_list(top, l::WORLD_DATABASE, save.id_pools.len());
    for (node, &(group, last_id)) in pool_nodes.zip(&save.id_pools) {
        b.put_u32(node, l::WD_GROUP, group);
        b.put_u32(node, l::WD_LAST_ID, last_id);
    }
}

fn write_add_ins(b: &mut Builder, top: Node, add_ins: &[SavedAddIn]) {
    let nodes = b.alloc_struct_list(top, l::ADD_INS_LIST, add_ins.len());
    for (node, add_in) in nodes.zip(add_ins) {
        b.put_str(node, l::ADD_IN_UID, &add_in.uid);
        for (i, name) in add_in.names.iter().take(ADD_IN_LANGUAGES).enumerate() {
            b.put_str(node, l::ADD_IN_FIRST_NAME + i as u32, name);
        }
    }
}
