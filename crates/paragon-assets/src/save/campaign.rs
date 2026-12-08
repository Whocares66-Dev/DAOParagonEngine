use super::Var;

/// A journal entry (`QEST`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedQuest {
    pub resref: String,
    pub parent: String,
    pub group: String,
    pub completed: bool,
    pub title: Option<u32>,
    pub text: Option<u32>,
    /// The Updated flag (changed since the player last looked); none in a JSON save from before it was kept.
    #[serde(default)]
    pub updated: Option<bool>,
    /// The tag of the area the quest sends the player to; none when the save has none.
    #[serde(default)]
    pub area: Option<String>,
    /// The quest's offer (`SavegameJournalOfferID` 16541, the entry's +0x180); none when the save has none.
    #[serde(default)]
    pub offer_id: Option<String>,
}

/// A world map's own saved state (`MAPO`, template 15): its tag, where the party is on it and the route being
/// travelled.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedWorldMapMap {
    /// `SavegameWorldmapMapTag` (16784).
    pub tag: String,
    /// `SavegameWorldmapMapPlayerLoc` (16785): the area string of the player's pin (the pin's +0x158, written by
    /// 0x007C639C), which the loader matches to the first pin of that area (0x007C5D60); "" for none.
    pub player: String,
    /// `SavegameWorldmapMapTravelPathBefore` (16796) and `...After` (16797): the route's points before a random
    /// encounter and after it (the map's +0xFC and +0x118), each point's x and y (16794, 16795).
    pub before: Vec<(f32, f32)>,
    pub after: Vec<(f32, f32)>,
}

/// No string id: core's `kNoStrref` (Savegame.h), what a TlkString with none reads and writes as.
pub(crate) const NO_STRREF: u32 = u32::MAX;

/// A group of the journal's PlotGroups as a save keeps it (16526 to 16529).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedJournalGroup {
    pub resref: String,
    /// The group's Priority (+0xD4, 0x4091).
    pub priority: u16,
    /// Whether it is open in the current list (+0xB4, 0x408F) and in the completed one (+0xC4, 0x4090).
    pub open_in_current: bool,
    pub open_in_completed: bool,
}

/// The module and its state (`MODU`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedCampaign {
    pub id: u32,
    pub resource: String,
    /// SavegameCreatureTimeBeforeDecay (16499): the global time a corpse stays, in ms (core: 60000 where the save lacks
    /// it); none in Paragon's own saves, which keep none.
    #[serde(default)]
    pub creature_time_before_decay: Option<i32>,
    /// The module's variables.
    pub vars: Vec<Var>,
    /// Where the campaign starts, which a save's writing makes where the party is: the area's tag
    /// and its position and facing (the vector of a direction, not a quaternion).
    pub entry_area: String,
    pub entry_area_list: String,
    pub entry_position: [f32; 3],
    pub entry_orientation: [f32; 3],
    /// Group ids and the groups each is hostile to.
    pub groups: Vec<(i32, Vec<i32>)>,
    pub journal_active: Vec<SavedQuest>,
    pub journal_completed: Vec<SavedQuest>,
    /// The journal's third list (Journal +0x44, `SavegameJournalOrphans` 16522, 0x408A): parts `AddEntry` filed before
    /// their quest was in the journal. None in Paragon's saves from before it was kept.
    #[serde(default)]
    pub journal_bare: Vec<SavedQuest>,
    /// The plot actions (id, state, count, updated).
    pub plot_actions: Vec<[i32; 4]>,
    pub plot_actions_enabled: bool,
    /// The plot actions' current set (`SavegamePlotActionsCurrentSet`), 0 for none; the bar shows that set. None in a
    /// Paragon save from before the bar (d3300e0), whose `plot_actions_enabled` is only that build's default.
    #[serde(default)]
    pub plot_actions_set: Option<i32>,
    /// The world map's primary map, and where the party is on it.
    pub world_map: String,
    /// The world map's secondary map (`SavegameWorldmapSecondaryMap` 16782, read into `WorldMap` +0x78 by 0x00701250):
    /// the one the map's toggle swaps to, "" for none (and in a Paragon save from before it was kept).
    #[serde(default)]
    pub world_map_secondary: String,
    /// The world map's GUI status (0 no use, 1 read only, 2 use) and each pin's state by map tag and pin tag (the map
    /// pins: 1 not active, 2 active, 3 greyed out, 4 unlockable, 5 completed, 6 destroyed).
    #[serde(default)]
    pub world_map_gui: i32,
    #[serde(default)]
    pub world_map_pins: Vec<(String, String, i32)>,
    /// The pins whose "activated once" flag is set (field 16792, the engine's pin +0x1B8: DAOLib
    /// dev/script_commands/arrays.md, "A journey as the engine runs it"), by map tag and pin tag. `None` in a save of
    /// Paragon's older JSON, which kept no flag: the world takes a pin that is not "not active" as having been active.
    #[serde(default)]
    pub world_map_activated: Option<Vec<(String, String)>>,
    /// Each map's player pin and route (`MapObject`'s saver 0x007C61B0 and loader 0x007C7DD0: fields 16784, 16785,
    /// 16796, 16797). Empty in a save of Paragon's older JSON, which kept none.
    #[serde(default)]
    pub world_map_maps: Vec<SavedWorldMapMap>,
    /// The pins saved with their flash on (field 16789, 0x4195 == 1; `MapLocation::LoadFromSave` 0x007F7090), by map
    /// tag and pin tag. Empty in a save of Paragon's older JSON, which kept none.
    #[serde(default)]
    pub world_map_flashing: Vec<(String, String)>,
    /// The pins saved with a name of non-empty text (field 16798, 0x419E), by map tag and pin tag, with its string
    /// reference.
    #[serde(default)]
    pub world_map_pin_names: Vec<(String, String, u32)>,
    /// The pins saved with a non-zero `LastState` (field 16793, 0x4199, the pin's +0x98: read by
    /// `MapLocation::LoadFromSave` 0x007F7090 at 0x007F7198, written by `MapLocation::SaveToStruct` 0x007F6B60 at
    /// 0x007F6BF7), by map tag and pin tag, with the value. Empty in a save of Paragon's older JSON, which kept none.
    #[serde(default)]
    pub world_map_pin_last_states: Vec<(String, String, i32)>,
    /// The last pin clicked (`SavegameWorldmapLastPinClicked` 16791, read into `WorldMap` +0xB8 by 0x00701250).
    #[serde(default)]
    pub world_map_last_pin: u32,
    /// The journal's plot destinations (SavegameJournalPlotDestinationList 16513): each object tag the map points to,
    /// and the GUIDs of the plots naming it (16514, 16515).
    #[serde(default)]
    pub plot_destinations: Vec<(String, Vec<String>)>,
    /// The journal's PlotGroups (the GROU list, SavegameJournalGroupList 16525), each added on a load by
    /// `Journal::AddPlotGroup` (0x006F7290, 0x006F73B0).
    #[serde(default)]
    pub journal_groups: Vec<SavedJournalGroup>,
    /// The journal's conversations, the newest first (SavegameJournalConversationList 16516): each its lines in the
    /// order said, as [speaker's name strref (0 for the player's), line strref, reply (1 for the player's)] (16518 to
    /// 16520; `Journal::AddConversationLine` 0x006F25E0, `AddPlayerConversationLine` 0x006F26B0). The "story so far"
    /// the journal's screen shows.
    #[serde(default)]
    pub journal_conversations: Vec<Vec<[u32; 3]>>,
    /// The journal's active (marked) quest (SavegameJournal's own SavegameJournalResRef, 16510): its plot's resref, or
    /// "" for none (DAOLib dev/SAVES.md).
    #[serde(default)]
    pub journal_marked: String,
    /// The journal's story text (SavegameJournalStoryText 16511, 0x407F; Journal+0x1A4, `Journal::WriteToSave`
    /// 0x006ED770 and `ReadFromSave` 0x006F7290): its string id, none where the save has none (core's kNoStrref) or is
    /// a Paragon save from before it was kept.
    #[serde(default)]
    pub journal_story_text: Option<u32>,
    /// The barks the ambient dialogue manager had under way (`SavegameAmbientDialog*` 16530, 0x4093 to 0x4096;
    /// `CAmbientDialogManager::WriteToSave` 0x006FE900, `ReadFromSave` 0x006FED90): each its owner, its speaker, its
    /// conversation's resource and the strref of the line it is at. None in a Paragon save from before they were kept.
    #[serde(default)]
    pub ambient_dialogs: Vec<SavedBark>,
}

/// A bark of the campaign's ambient dialogue manager, as a save keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedBark {
    pub owner: u32,
    pub speaker: u32,
    pub conversation: String,
    pub line: u32,
}

#[cfg(test)]
mod quest_tests {
    use super::SavedQuest;

    #[test]
    fn a_json_quest_without_the_flag_and_tag_loads() {
        let old = r#"{"resref":"q","parent":"p","group":"g","completed":false,"title":1,"text":null}"#;
        let q: SavedQuest = serde_json::from_str(old).unwrap();
        assert_eq!((q.updated, q.area), (None, None));
    }

    #[test]
    fn the_flag_and_tag_round_trip() {
        let q = SavedQuest {
            resref: "q".into(),
            updated: Some(true),
            area: Some("den200ar_alienage".into()),
            ..Default::default()
        };
        let back: SavedQuest = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        assert_eq!(back, q);
    }
}
