//! A saved game of the original (DAOLib dev/SAVES.md; issue #20): `<name>.das`, GFF4 of type SAVE. The plain Rust
//! structs here are Paragon's model of a save, the one its own JSON saves (capture.rs) share and [`write`] writes
//! through `paragon-formats`. An original's save is read into it by paragon-data's `savegame` over paragon-formats'
//! reader (#565).
//!
//! A creature's stats are none (`has_stats` false) for a template whose Combatant flag is set: the writer saves
//! combatants' stats only, so none means the template keeps its stats, not that the creature was never active.

mod area;
mod campaign;
mod creature;
mod party;
mod paths;
mod state;
mod write;

pub use area::*;
pub use campaign::*;
pub use creature::*;
pub use party::*;
pub use paths::*;
pub use state::*;
pub use write::{Written, blank};

/// A save's metadata (`.das.met`): what the load screen shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Meta {
    pub area: String,
    pub character: String,
    pub name: String,
    pub seconds_played: i32,
    pub level: i32,
    pub class: i32,
    pub gender: i32,
    pub race: i32,
    pub background: i32,
    /// The journal's story so far (SavegameMetaStoryText 16511), which the load screen shows beside the save; a write
    /// leaves the file's.
    #[serde(default)]
    pub story: String,
    /// The modules the save was made in (16809, "single player;") and their overrides (16810, "SP;"), which the hero
    /// import lists a hero by (`SaveLoadProxy::RefreshHeroes` 0x006CFB60); a write leaves the file's.
    #[serde(default)]
    pub modules: String,
    #[serde(default)]
    pub module_overrides: String,
}

/// A save: its campaign, the hero, the party, the plots and the areas it keeps, read whole (an original's by
/// paragon-data's `savegame`, over paragon-formats' reader) or made by Paragon's capture.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Save {
    /// The areas the save holds, each read whole.
    #[serde(default)]
    pub areas: Vec<SavedArea>,
    pub campaign: SavedCampaign,
    pub hero: SavedCreature,
    pub party: SavedParty,
    /// Whether the file had a PartyList (16003), which `GetPartyListStruct` (0x00642F60) answers no struct without: the
    /// hero import refuses such a save (`CreateHeroFromChargen` 0x0069DF70). A save of Paragon's own always has one.
    #[serde(default = "has_party_by_default")]
    pub has_party: bool,
    /// The seconds played (SavegamePlayerTimePlayed).
    pub seconds_played: i32,
    /// The build that wrote the save (SavegameVersion's BuildNumber 16770) and its SaveVersionInternal (16771), which a
    /// load checks (`SaveGame::IsSupportedVersion` 0x00645510: [`Save::supported`]); 0 for a save of Paragon's own.
    pub build: i32,
    #[serde(default)]
    pub save_version: i32,
    /// Whether a cheat was used (SavegameVersion's SavegameCheatUsed 16007 = 0x3E87): `SetCheatUsedFlag` (0x00643570)
    /// sets it on the game's save and nothing clears it, so a game loaded from a save that has it goes on having it. A
    /// save written before the field existed has none (the default), as an old save of the original does.
    #[serde(default)]
    pub cheat_used: bool,
    /// The player's area-map zoom and legend (PLYR's SavegamePlayerMapZoom 16295 and MapLegend 16296, `CCPlayer` +0x64
    /// and +0x74). A save written before they were kept has a new party's, 1.0 and false (`CreateParty` 0x0069D200),
    /// which is what the engine's load leaves where the fields are not there (0x0069DC53).
    #[serde(default = "new_party_map_zoom")]
    pub map_zoom: f32,
    #[serde(default)]
    pub map_legend: bool,
    /// The add-ins the save was made with (SavegameAddIns 16006), read from an original's file; Paragon's own keep
    /// none.
    #[serde(default)]
    pub add_ins: Vec<SavedAddIn>,
    /// The tags of the areas the save keeps.
    pub area_tags: Vec<String>,
    /// The world timer (SavegameWorldTimer): the day and the milliseconds into it.
    pub world_timer: (i32, i32),
    /// The effect counter (SavegameEffectStartingID): the id of the next effect made.
    pub next_effect_id: i32,
    /// The last id of the world database's group 0 (SavegameWorldDBLastID): where the game numbered the
    /// objects it made, so the next is one more.
    pub last_object_id: u32,
    /// Every id pool the save holds (SavegameWorldDatabase 16500, a WDBE each): the pool's number and its last id, in
    /// file order. Read from an original's file; a Paragon save from before they were kept has none, and its
    /// `last_object_id` stands for pool 0.
    #[serde(default)]
    pub id_pools: Vec<(u32, u32)>,
    /// The AI master's queue: the events still to come, by the world timer.
    #[serde(default)]
    pub events: Vec<SavedEvent>,
}

/// MapZoom's value in a new party (`CreateParty` 0x0069D200, `push 0x3f800000` to the attribute's Set).
fn new_party_map_zoom() -> f32 {
    1.0
}

fn has_party_by_default() -> bool {
    true
}

/// An add-in a save was made with (core's `AddIn`): its uid and its name in each of the ten languages, in core's
/// `AddInLanguage` order (English, French, Italian, German, Spanish, Polish, Russian, Pseudo, Czech, Hungarian).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedAddIn {
    pub uid: String,
    pub names: Vec<String>,
}

impl Save {
    /// A save made of its parts, with no file behind it (Paragon's own saves: Paragon's `capture.rs`).
    pub fn from_parts(
        campaign: SavedCampaign,
        hero: SavedCreature,
        party: SavedParty,
        areas: Vec<SavedArea>,
        area_tags: Vec<String>,
        seconds_played: i32,
        last_object_id: u32,
    ) -> Self {
        Self {
            areas,
            campaign,
            hero,
            party,
            has_party: true,
            seconds_played,
            build: 0,
            save_version: 0,
            cheat_used: false,
            map_zoom: new_party_map_zoom(),
            map_legend: false,
            add_ins: Vec::new(),
            area_tags,
            world_timer: (0, 0),
            events: Vec::new(),
            next_effect_id: 0,
            last_object_id,
            id_pools: Vec::new(),
        }
    }

    /// Whether the engine's load takes the save (`SaveGame::Read` 0x00645650 asks `SaveGame::IsSupportedVersion`
    /// 0x00645510, DAOLib dev/SAVES.md, "What a load refuses"): its SaveVersionInternal at 0 or more and its
    /// BuildNumber at 8183 or more (the byte at 0xC347A8 that would waive the build's test is never set).
    pub fn supported(&self) -> bool {
        const FIRST_BUILD: i32 = 8183;
        self.save_version >= 0 && self.build >= FIRST_BUILD
    }

    /// The area the save keeps under a tag (the case not minded, as `CSAreaList::FindArea` 0x006FA910 finds it); none
    /// if it keeps none, or keeps one whose ObjectID is -1, which the engine ignores whole (`CCArea::Load` 0x0068B1B0
    /// passes no struct then, and the area is built from its .are alone).
    pub fn area(&self, tag: &str) -> Option<SavedArea> {
        self.areas
            .iter()
            .find(|a| a.tag.eq_ignore_ascii_case(tag))
            .filter(|a| a.used())
            .cloned()
    }
}

#[cfg(test)]
mod supported_tests {
    use super::Save;

    fn save(build: i32, save_version: i32) -> Save {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.build = build;
        save.save_version = save_version;
        save
    }

    /// `SaveGame::IsSupportedVersion` (0x00645510): a SaveVersionInternal of 0 or more (`SETGE` at 0x00645610) with a
    /// BuildNumber of 8183 or more (0x0064561C) is a save the load takes.
    #[test]
    fn is_supported_version_0x00645510_takes_a_good_version_and_a_new_build() {
        assert!(save(8183, 0).supported());
        assert!(save(9000, 3).supported());
    }

    /// 0x00645605 to 0x00645610: a negative SaveVersionInternal is refused, -1 (an absent field's default, 0x006455B2)
    /// as any other, however new the build.
    #[test]
    fn is_supported_version_0x00645510_refuses_a_negative_version() {
        assert!(!save(9000, -1).supported(), "an absent SaveVersionInternal reads as -1");
        assert!(!save(9000, -5).supported());
    }

    /// 0x0064561C to 0x00645624: a BuildNumber below 8183 is refused with a good version, -1 (an absent field's
    /// default, 0x00645583) too.
    #[test]
    fn is_supported_version_0x00645510_refuses_an_old_build() {
        assert!(!save(8000, 3).supported());
        assert!(!save(-1, 3).supported(), "an absent BuildNumber reads as -1");
    }

    /// `JGE` at 0x00645622: 8183 itself passes the build's test, 8182 does not.
    #[test]
    fn is_supported_version_0x00645510_takes_build_8183_and_not_8182() {
        assert!(save(8183, 1).supported());
        assert!(!save(8182, 1).supported());
    }
}
