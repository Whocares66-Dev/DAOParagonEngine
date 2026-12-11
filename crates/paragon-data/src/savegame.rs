//! A saved game of the original read by paragon-formats ([`paragon_formats::save`]) into Paragon's model of a save:
//! paragon-assets's [`paragon_assets::save::Save`] and its `Saved*` records, the one model Paragon's own saves (the app's
//! capture) share and DAOLib's typed writer writes. The model stays paragon-assets's until the writer is Paragon's (#565,
//! stage 4's writing half); only the reading is paragon-formats'.
//!
//! The records are taken field for field. Where paragon-formats gives a field as none (the struct lacks it, or, where
//! the engine's loader asks `IsFieldUnset`, leaves it unset) the model takes:
//! - none, where the model's field is an `Option` too: the load keeps the object's own value, and DAOLib's typed writer
//!   leaves the file's field as it is;
//! - the value the engine's loader takes for none, where paragon-formats' doc names one (a creature's importance, the
//!   effect counter, the player's map zoom);
//! - for a creature's corpse clock, which the model keeps with its absence, the raw value of an unset slot (every bit
//!   set), which DAOLib's typed writer lays back over a field the file has;
//! - else the value DAOLib's reader gave for an absent field (0, false, empty, team -1, the identity orientation). For
//!   a field paragon-formats gives as none because it is unset (its loader asks `IsFieldUnset`), DAOLib's reader gave
//!   the slot's raw value instead (-1, a NaN, 255); the model has no room for the difference, and takes the absent
//!   field's value, which is what the loaders end with for an unset field (the object keeps what it was made with).
//!
//! Where paragon-formats follows the exe and DAOLib did not, the model takes the exe's: an item's stack is the file's
//! (DAOLib raised it to 1), the follower state is read as the signed byte the engine reads, the time played of an unset
//! field is 0, an area's creature filter and the corpses' decay time are none where absent or unset (the loaders' -1
//! and 60000), and the party's run flag is none where unset.

use paragon_assets::save as model;
use paragon_core::save::story_so_far::StorySoFar;
use paragon_formats::save as read;
use std::path::Path;
use std::sync::Arc;

mod area;
mod campaign;
mod creature;
mod records;
mod story;

pub use story::story_for_file;

use area::area;
use campaign::{campaign, party};
use creature::creature;
use records::event;
use story::story_of;

/// The talk tables' id of no string, as a field holds it.
const NO_STRREF: u32 = u32::MAX;

/// A quaternion that turns nothing (x, y, z, w): the orientation DAOLib's reader gave an object whose struct has none.
const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// The team DAOLib's reader gave a creature or a placeable whose struct has none: no team.
const NO_TEAM: i32 = -1;

/// The effect counter the load takes where the field is absent or unset (`GameModeLoading::UpdateGameLoad` 0x006C76F0;
/// paragon-formats' `Save::next_effect_id`).
const LOADER_NEXT_EFFECT_ID: i32 = 1;

/// The save in a `.das`'s bytes, read whole: an error for bytes that are no save, and for a save with no hero, which
/// the engine's load refuses (`LoadFromSavegame` fails, `LoadFailureCharacter`).
pub fn parse(bytes: &[u8]) -> Result<model::Save, String> {
    parse_with_story(bytes).map(|(save, _)| save)
}

/// [`parse`], with the save's story so far as core holds it (16008, [`paragon_core::save::story_so_far`]).
pub fn parse_with_story(bytes: &[u8]) -> Result<(model::Save, StorySoFar), String> {
    let gff = paragon_formats::gff4::File::parse(bytes).map_err(|e| e.to_string())?;
    let mut save = read::Save::parse_file(&gff).map_err(|e| e.to_string())?;
    let story = story_of(std::mem::take(&mut save.story));
    let schema = gff.over(&[]);
    let file: Arc<[u8]> = Arc::from(bytes);
    Ok((save_of(save, &file, &schema)?, story))
}

/// A save's `.das` file, read whole.
pub fn open(path: &Path) -> Result<model::Save, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&bytes)
}

/// A save's metadata (`.das.met`), every string whole.
pub fn meta(bytes: &[u8]) -> Result<model::Meta, String> {
    let m = read::meta::Meta::parse(bytes).map_err(|e| e.to_string())?;
    Ok(model::Meta {
        area: m.area,
        character: m.character,
        name: m.name,
        seconds_played: m.seconds_played,
        level: m.level,
        class: m.class,
        gender: m.gender,
        race: m.race,
        background: m.background,
        story: m.story,
        modules: m.modules,
        module_overrides: m.module_overrides,
    })
}

fn save_of(
    s: read::Save,
    file: &Arc<[u8]>,
    schema: &paragon_formats::gff4::File<'static>,
) -> Result<model::Save, String> {
    let last_object_id = s.last_object_id();
    let area_tags = s.area_tags().map(str::to_owned).collect();
    let hero = s.hero.ok_or("the save has no hero (SavegamePlayerCharChar)")?;
    let has_party = s.party.is_some();
    // The model's own maker gives a new party's map settings (1.0 and false, `CreateParty` 0x0069D200), which the
    // player's load leaves where the save has no zoom (`CCPlayer::LoadFromSavegame` 0x0069DBB0, 0x0069DC53).
    let mut save = model::Save::from_parts(
        campaign(s.campaign),
        creature(hero),
        s.party.map_or_default(party),
        s.areas.into_iter().map(|a| area(a, file, schema)).collect(),
        area_tags,
        s.seconds_played,
        last_object_id,
    );
    save.has_party = has_party;
    save.build = s.version.build;
    save.save_version = s.version.save_version;
    save.cheat_used = s.version.cheat_used;
    if let Some(zoom) = s.map_zoom {
        save.map_zoom = zoom;
        save.map_legend = s.map_legend.unwrap_or(false);
    }
    save.add_ins = s
        .add_ins
        .into_iter()
        .map(|a| model::SavedAddIn {
            uid: a.uid,
            names: a.names,
        })
        .collect();
    save.world_timer = s.world_timer;
    save.next_effect_id = s.next_effect_id.unwrap_or(LOADER_NEXT_EFFECT_ID);
    save.id_pools = s.id_pools;
    save.events = s.events.into_iter().map(event).collect();
    Ok(save)
}
