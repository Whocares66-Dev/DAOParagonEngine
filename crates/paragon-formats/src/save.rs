//! A saved game of the original (`<name>.das`): a GFF4 ([`crate::gff4`]) of type `SAVE`, read into plain records.
//!
//! Sources: the game's saves; DAOLib's reading (`src/dao/core/Savegame.cpp`, `Savegame.h`, `SavegameLabels.h`,
//! `SaveMeta.cpp` at daa5266, and its `dev/SAVES.md`), whose labels and widths this follows; and the exe's loaders
//! (DAODecomp), named in each part, which this follows where they differ from DAOLib. The records mirror paragon-assets's
//! `Saved*` field for field, so that a caller moves from one to the other by name.
//!
//! # The file
//!
//! The top struct (`SAVE`) holds the campaign (16000, `MODU`), the areas kept (16001, a list of `ARE1`), the player
//! (16002, `PLYR`, with the hero's `CRP1`), the party (16003, `PRTY`), the version (16004, `VERS`), the game's state
//! (16005, `GMST`), the add-ins (16006), the story so far (16008, `SSF1`, [`story`]) and the world database's id pools
//! (16500, `WDBE` each).
//!
//! # The load's order
//!
//! `GameModeLoading::UpdateGameLoad` (0x006C76F0) restores a save step by step, and the parts are read in its order:
//! the world database ([`meta`]'s id pools) and the game state's clock and effect counter ([`events`]); the campaign
//! ([`campaign`], with the journal and plots of [`journal`] and the [`world_map`]), the hero's gender choosing the
//! talk tables' (the hero's appearance in [`creature`]); the party made with the party list's ObjectID; the player
//! and the hero ([`party`], [`creature`]); the party ([`party`], with its [`item`]s and plots); the areas ([`area`],
//! with their [`placeable`]s, [`trigger`]s, creatures, waypoints, stores, sound objects and areas of effect, and on
//! every object its [`effect`]s, commands and [`variables`]); and last the AI master's event queue ([`events`]).
//!
//! # Absent, unset, and the defaults
//!
//! The engine's getters read a field where the struct's template has it and give the caller's default where it has
//! not; most of a save's loaders pass the object's own value as that default, the object having been made from its
//! template first. So a field that a loader reads over an object (a creature, an item, a placeable, a trigger, a
//! waypoint, a store, an area of effect, an effect's priority, a party flag) is an `Option` here, none where the file
//! lacks it, and its doc says what the loader keeps. Where a loader also asks `IsFieldUnset` (a slot of 0xFF bytes) and
//! keeps its value for such a field too, that field is none for an unset slot as well; every such field says so.
//! Where a loader passes a constant instead (the journal's entries, the world map, the event queue, a sound object, the
//! campaign's entry), the field is that constant where absent, and the part's doc says which.
//!
//! Every read is bounds-checked: [`Save::parse`] answers an error for bytes that are no GFF4 or no save, and a part
//! that fails to read gives what it held, as a damaged save loads in the engine. Nothing here panics on any bytes.
//!
//! # What is read
//!
//! Every part paragon-assets's `Saved*` records carry, from the version and the metadata to the event queue. Left out,
//! though the loaders read them: a creature's looping animation, interaction radius, ghost, statue,
//! show-as-ally, can-change-equipment, max items, crafting recipes, treasure group, default sound set and minimised
//! headers; a placeable's RoomIDs (not saved); a trap's and a transition's fields (written, ignored on load).

pub mod area;
pub mod campaign;
pub mod creature;
pub mod effect;
pub mod events;
mod fields;
pub mod item;
pub mod journal;
pub mod labels;
pub mod meta;
pub mod party;
pub mod placeable;
pub mod story;
pub mod trigger;
pub mod variables;
pub mod world_map;
pub mod write;

#[cfg(test)]
mod tests;

pub use area::{SavedAoe, SavedArea, SavedMapNote, SavedSound, SavedStore, SavedWaypoint};
pub use campaign::{SavedBark, SavedCampaign};
pub use creature::{Quickslot, SavedAppearance, SavedCreature, SavedPortrait, SavedTacticEntry, SavedTactics, Stat};
pub use effect::{DataArrays, SavedCommand, SavedEffect, SavedSubaction};
pub use events::{SavedEvent, SavedScriptEvent};
pub use item::SavedItem;
pub use journal::{SavedJournalGroup, SavedPlot, SavedQuest};
pub use meta::{Meta, SavedAddIn, Version};
pub use party::{SavedParty, SavedStoredItem};
pub use placeable::SavedPlaceable;
pub use story::{StoryEvent, StoryItem, StoryLevelUp, StorySoFar};
pub use trigger::{SavedMusic, SavedTrigger};
pub use variables::{Var, VarValue};
pub use world_map::{SavedMap, SavedPin, SavedWorldMap};
pub use write::{Written, blank};

use crate::bytes::ReadError;
use crate::gff4::{File, Struct};

/// The engine's id of no object.
pub const NO_OBJECT: u32 = u32::MAX;
/// The talk tables' id of no string, as a field holds it (`kNoStrref`).
pub const NO_STRREF: u32 = crate::gff4::NULL;
/// The world database's group whose last id is the objects' (`last_object_id`).
pub(crate) const OBJECT_GROUP: u32 = 0;
/// The ids an entry of the objects' pool is taken in (`IdPool::Load` 0x004D5CD0: `v >= first && v < last`): the pool
/// `CreateIdPools` (0x004D59A0) makes from 1 to 0x3FFFFFFF.
pub(crate) const OBJECT_IDS: std::ops::Range<u32> = 1..0x3FFF_FFFF;

/// Where a record was read from: a struct of a template at a place in the file's bytes, which
/// [`crate::gff4::File::struct_at`] gives back, for a caller that reads the fields a load takes by their labels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub template: usize,
    pub offset: usize,
}

impl Source {
    fn of(s: &Struct<'_>) -> Self {
        Self {
            template: s.template_index(),
            offset: s.offset(),
        }
    }
}

/// A saved game, read whole.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Save {
    /// The campaign; the record's default where the save has no campaign struct.
    pub campaign: campaign::SavedCampaign,
    /// The hero (the PLYR's CRP1); none where the save has none, which the engine's load refuses
    /// (`LoadFromSavegame` fails, `LoadFailureCharacter`).
    pub hero: Option<creature::SavedCreature>,
    /// The party; none where the save has no party list, which the engine tells from an empty one
    /// (`GetPartyListStruct` 0x00642F60 answers no struct) and the hero import refuses (0x0069DF70).
    pub party: Option<party::SavedParty>,
    /// The areas kept, in the list's order.
    pub areas: Vec<area::SavedArea>,
    /// The seconds played (16298); 0 where absent or unset.
    pub seconds_played: i32,
    pub version: meta::Version,
    /// The player's area-map zoom (16295) and legend (16296, read only with the zoom); none keeps a new party's, 1.0
    /// and false (`CreateParty` 0x0069D200).
    pub map_zoom: Option<f32>,
    pub map_legend: Option<bool>,
    /// The add-ins the save was made with (`SavegameAddinsList`, field 16006); `None` when not supplied (preserving
    /// the base file's add-ins in [`Save::write_original`]), `Some(Vec::new())` when supplied empty (clearing the base
    /// file's add-ins, matching `AddInsManager::WriteToSave` 0x005F03D0 resizing to 0 when every add-in is disabled).
    pub add_ins: Option<Vec<meta::SavedAddIn>>,
    /// The world timer (16700): the day and the milliseconds into it; 0 where absent.
    pub world_timer: (i32, i32),
    /// The effect counter (16626): the id of the next effect made; none where absent or unset, which the load takes as
    /// 1 (`UpdateGameLoad` 0x006C76F0).
    pub next_effect_id: Option<i32>,
    /// Every id pool (16500): its group and its last id, in file order.
    pub id_pools: Vec<(u32, u32)>,
    /// The AI master's queue: the events still to come.
    pub events: Vec<events::SavedEvent>,
    /// The story so far (16008), which the game goes on appending to after the load; `None` preserves the base file's
    /// story when overlaying in [`Save::write_original`].
    #[cfg_attr(feature = "serde", serde(skip))]
    pub story: Option<story::StorySoFar>,
}

/// Minimal header fields read from a `.das` file for pre-load validation (`SaveGame::Read` 0x00645650,
/// `GetCampaignResource`, `SaveGame::LoadAddInNames` 0x00647280) without parsing areas, creatures, or events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveHeader {
    pub version: meta::Version,
    pub campaign_resource: String,
    pub add_ins: Option<Vec<meta::SavedAddIn>>,
}

impl SaveHeader {
    /// Whether the engine's load takes the save (`SaveGame::IsSupportedVersion` 0x00645510).
    pub fn supported(&self) -> bool {
        self.version.supported()
    }

    /// Reads the header fields from a parsed GFF4 `SAVE` root struct (shared by [`Self::parse`] and [`Save::parse_file`]).
    fn read_root(top: &Struct<'_>) -> Self {
        Self {
            version: top.child(labels::VERSION).map_or_default(|v| meta::Version::read(&v)),
            campaign_resource: top
                .child(labels::CAMPAIGN)
                .map_or_default(|c| campaign::SavedCampaign::read_resource(&c)),
            add_ins: meta::add_ins(top),
        }
    }

    /// Parses only the version, campaign resource, and add-in list from `.das` bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        let file = File::parse(bytes)?;
        let top = save_root(&file)?;
        Ok(Self::read_root(&top))
    }
}

/// The hero (and, for a full import, party) fields read from a `.das` file for character import
/// (`SaveLoadProxy::ImportHeroFromSave` 0x006D1850 → `CCPlayer::CreateHeroFromChargen` 0x0069DF10)
/// without parsing saved areas, campaign journals, AI events, or story records.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveImport {
    pub version: meta::Version,
    pub campaign_resource: String,
    pub hero: Option<creature::SavedCreature>,
    pub has_party: bool,
    pub party: Option<party::SavedParty>,
}

impl SaveImport {
    /// Parses the header, hero record, and (when `include_party` is true) party record from `.das` bytes.
    pub fn parse(bytes: &[u8], include_party: bool) -> Result<Self, ReadError> {
        let file = File::parse(bytes)?;
        let top = save_root(&file)?;
        let header = SaveHeader::read_root(&top);
        let player = top.child(labels::PLAYERCHAR).map_or_default(|p| party::player(&p));
        let party_struct = top.child(labels::PARTY_LIST);
        let has_party = party_struct.is_some();
        let party = include_party
            .then(|| party_struct.map(|p| party::SavedParty::read(&p)))
            .flatten();
        Ok(Self {
            version: header.version,
            campaign_resource: header.campaign_resource,
            hero: player.hero,
            has_party,
            party,
        })
    }
}

fn save_root<'f>(file: &'f File<'f>) -> Result<Struct<'f>, ReadError> {
    if file.file_type() != "SAVE" {
        return Err(ReadError {
            at: 12,
            what: "a GFF4 of another type than a saved game (SAVE)",
        });
    }
    file.root().ok_or(ReadError {
        at: 20,
        what: "a saved game with no struct",
    })
}

impl Save {
    /// A save made of its parts, with no file behind it (Paragon's own saves).
    pub fn from_parts(
        campaign: campaign::SavedCampaign,
        hero: creature::SavedCreature,
        party: party::SavedParty,
        areas: Vec<area::SavedArea>,
        seconds_played: i32,
        last_object_id: u32,
    ) -> Self {
        let id_pools = if OBJECT_IDS.contains(&last_object_id) {
            vec![(OBJECT_GROUP, last_object_id)]
        } else {
            Vec::new()
        };
        Self {
            campaign,
            hero: Some(hero),
            party: Some(party),
            areas,
            seconds_played,
            version: meta::Version::default(),
            map_zoom: None,
            map_legend: None,
            add_ins: None,
            world_timer: (0, 0),
            next_effect_id: None,
            id_pools,
            events: Vec::new(),
            story: None,
        }
    }

    /// Whether the engine's load takes the save (`SaveGame::IsSupportedVersion` 0x00645510).
    pub fn supported(&self) -> bool {
        self.version.supported()
    }

    /// The player's area-map zoom, defaulting to a new party's 1.0 (`CreateParty` 0x0069D200).
    pub fn map_zoom_or_default(&self) -> f32 {
        self.map_zoom.unwrap_or(1.0)
    }

    /// The player's area-map legend flag, read only when `map_zoom` is present (`CCPlayer::LoadFromSavegame`
    /// 0x0069DBB0).
    pub fn map_legend_or_default(&self) -> bool {
        self.map_zoom.and(self.map_legend).unwrap_or(false)
    }

    /// The effect counter, defaulting to the loader's 1 (`UpdateGameLoad` 0x006C76F0).
    pub fn next_effect_id_or_default(&self) -> i32 {
        self.next_effect_id.unwrap_or(1)
    }

    /// The save in a `.das`'s bytes: an error for bytes that are no GFF4, of another type than `SAVE`, or with no
    /// struct.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        let file = File::parse(bytes)?;
        Self::parse_file(&file)
    }

    /// Parses a save from an already-parsed GFF4 [`File`], avoiding a second header/template parse when the caller
    /// also retains the file's schema.
    pub fn parse_file(file: &File<'_>) -> Result<Self, ReadError> {
        let top = save_root(file)?;
        let header = SaveHeader::read_root(&top);
        let state = top.child(labels::GAME_STATE).map_or_default(|g| events::read(&g));
        let player = top.child(labels::PLAYERCHAR).map_or_default(|p| party::player(&p));
        Ok(Self {
            campaign: top
                .child(labels::CAMPAIGN)
                .map_or_default(|c| campaign::SavedCampaign::read(&c)),
            hero: player.hero,
            party: top.child(labels::PARTY_LIST).map(|p| party::SavedParty::read(&p)),
            areas: top.map_structs(labels::AREA_LIST, area::SavedArea::read),
            seconds_played: player.seconds_played,
            version: header.version,
            map_zoom: player.map_zoom,
            map_legend: player.map_legend,
            add_ins: header.add_ins,
            world_timer: state.world_timer,
            next_effect_id: state.next_effect_id,
            id_pools: meta::id_pools(&top),
            events: state.events,
            story: Some(story::StorySoFar::read(&top)),
        })
    }

    /// The tags of the areas the save keeps, in order.
    pub fn area_tags(&self) -> impl Iterator<Item = &str> {
        self.areas.iter().map(|a| a.tag.as_str())
    }

    /// The area of a tag, found as `CSAreaList::FindArea` (0x006FA910) finds it: both tags upper-cased in ASCII, so
    /// the case does not matter. None where the save keeps none, or keeps one the engine ignores
    /// ([`area::SavedArea::used`]).
    pub fn area(&self, tag: &str) -> Option<&area::SavedArea> {
        self.areas
            .iter()
            .find(|a| a.tag.eq_ignore_ascii_case(tag))
            .filter(|a| a.used())
    }

    /// The last id of the objects' pool (group 0): where the game numbered the objects it made, as
    /// `WorldDatabase::ReadFromSave` (0x004D5D00) leaves it. Every entry is dispatched by its group, wherever it stands
    /// in the list (an original's lists group 1 first, then 0, then 2), and `IdPool::Load` (0x004D5CD0) takes an
    /// entry's id only where it lies in the pool's range, so the last such entry of group 0 wins; with none the new
    /// pool's, 0 (`IdPool::IdPool` 0x004D5920: `first - 1`).
    pub fn last_object_id(&self) -> u32 {
        self.id_pools
            .iter()
            .rev()
            .find(|&&(group, last)| group == OBJECT_GROUP && OBJECT_IDS.contains(&last))
            .map_or(0, |&(_, last)| last)
    }
}
