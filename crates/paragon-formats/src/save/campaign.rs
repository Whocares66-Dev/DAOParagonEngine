//! The campaign and the module's state (`MODU`, the top struct's 16000), read by the module's load (0x005FF8B0) in the
//! order the entry area list, the entry area, its position and orientation, the time before decay, the variables, the
//! groups (replacing all), the journal, the world map, the plot actions, the resource, the ambient dialogues. The
//! module's own ObjectID (23) is written and ignored on load.
//!
//! A value the struct lacks is the loader's own default (0, empty; the entry's orientation (1, 0, 0), `ReadVector3ById`
//! with that default at CCModule.cpp:870), except the time before decay, which is none where absent or unset.

use super::fields;
use super::journal::{self, SavedJournalGroup, SavedQuest};
use super::labels as l;
use super::variables::{self, Var};
use super::world_map::{self, SavedWorldMap};
use crate::gff4::Struct;

/// The entry's facing where the struct has none: the module's default (CCModule.cpp:874).
const DEFAULT_ENTRY_ORIENTATION: [f32; 3] = [1.0, 0.0, 0.0];

/// A bark of the campaign's ambient dialogue manager, as a save keeps it (16530: 16531 to 16534;
/// `CAmbientDialogManager::ReadFromSave` 0x006FED90).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedBark {
    pub owner: u32,
    pub speaker: u32,
    pub conversation: String,
    /// The string reference of the line it is at.
    pub line: u32,
}

/// The module and its state (`MODU`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedCampaign {
    /// The module's ObjectID as written (-1 where absent); the engine's load ignores it.
    pub id: u32,
    /// The campaign's .cif (16014).
    pub resource: String,
    /// SavegameCreatureTimeBeforeDecay (16499): the global time a corpse stays, in ms; none where absent or unset,
    /// which the loader takes as 60000 (CCModule.cpp:878).
    pub creature_time_before_decay: Option<i32>,
    pub vars: Vec<Var>,
    /// Where the party is at the save: the area's tag (17101), its area list (17100), its position (17102) and facing
    /// (17103, a direction, not a quaternion).
    pub entry_area: String,
    pub entry_area_list: String,
    pub entry_position: [f32; 3],
    pub entry_orientation: [f32; 3],
    /// Group ids and the groups each is hostile to (16450: 16451, 16452), none where the save has not the list.
    pub groups: Option<Vec<(i32, Vec<i32>)>>,
    pub journal_active: Vec<SavedQuest>,
    pub journal_completed: Vec<SavedQuest>,
    /// The journal's orphans (16522).
    pub journal_bare: Vec<SavedQuest>,
    /// The plot actions (16843): id, state, count, updated (0x006FD0B0 reads an absent count as 0).
    pub plot_actions: Vec<[i32; 4]>,
    pub plot_actions_enabled: bool,
    /// The plot actions' current set (16842), 0 for none.
    pub plot_actions_set: i32,
    /// The module's WRLD record (16780).
    pub world_map: SavedWorldMap,
    /// The journal's plot destinations (16513): each object tag the map points to and the GUIDs of the plots naming it.
    pub plot_destinations: Vec<(String, Vec<String>)>,
    pub journal_groups: Vec<SavedJournalGroup>,
    /// The journal's conversations, the newest first (16516): each its lines in the order said, as the speaker's name's
    /// string reference (0 for the player's), the line's, and the reply flag (1 for the player's).
    pub journal_conversations: Vec<Vec<[u32; 3]>>,
    /// The journal's marked quest (16510): its plot's resref, empty for none.
    pub journal_marked: String,
    /// The journal's story text (16511): its string reference, none where the field is absent.
    pub journal_story_text: Option<u32>,
    /// The story text's own string, "" for none: what 16511 carries beside its string reference, read and written
    /// with it (`Journal::ReadFromSave` 0x006F7290, `Journal::WriteToSave` 0x006ED770).
    pub journal_story_text_string: String,
    pub ambient_dialogs: Vec<SavedBark>,
}

impl SavedCampaign {
    /// Reads only the campaign `.cif` resource name (`SavegameCampaignResource`, field 16014).
    pub(super) fn read_resource(s: &Struct<'_>) -> String {
        fields::text(s, l::CAMPAIGN_RESOURCE).unwrap_or_default()
    }

    pub(super) fn read(s: &Struct<'_>) -> Self {
        let journal = s.child(l::JOURNAL).map_or_default(|j| journal::read(&j));
        let map = s.child(l::WORLDMAP).map_or_default(|w| world_map::read(&w));
        let actions = s.child(l::PLOT_ACTIONS);
        Self {
            id: fields::dword(s, l::OBJECT_ID).unwrap_or(super::NO_OBJECT),
            resource: Self::read_resource(s),
            creature_time_before_decay: fields::unset_aware(s, l::CREATURE_TIME_BEFORE_DECAY, fields::int),
            vars: variables::read(s),
            entry_area: fields::text(s, l::CAMPAIGN_CIF_ENTRY_AREA).unwrap_or_default(),
            entry_area_list: fields::text(s, l::CAMPAIGN_CIF_ENTRY_AREA_LIST).unwrap_or_default(),
            entry_position: fields::vec3(s, l::CAMPAIGN_CIF_ENTRY_POSITION).unwrap_or_default(),
            entry_orientation: fields::vec3(s, l::CAMPAIGN_CIF_ENTRY_ORIENTATION).unwrap_or(DEFAULT_ENTRY_ORIENTATION),
            groups: s.has(l::GROUP_LIST).then(|| {
                s.structs(l::GROUP_LIST)
                    .iter()
                    .map(|g| {
                        (
                            fields::int(g, l::GROUP_ID).unwrap_or(0),
                            fields::ints(g, l::GROUP_HOSTILES),
                        )
                    })
                    .collect()
            }),
            journal_active: journal.active,
            journal_completed: journal.completed,
            journal_bare: journal.orphans,
            plot_actions: actions
                .iter()
                .flat_map(|a| a.structs(l::PLOT_ACTIONS_LIST))
                .map(|a| {
                    [
                        i32::from(fields::word(&a, l::PLOT_ACTION_ID).unwrap_or(0)),
                        i32::from(fields::word(&a, l::PLOT_ACTION_STATE).unwrap_or(0)),
                        fields::int(&a, l::PLOT_ACTION_COUNT).unwrap_or(0),
                        fields::sbyte(&a, l::PLOT_ACTION_UPDATED).unwrap_or(0),
                    ]
                })
                .collect(),
            plot_actions_enabled: actions
                .as_ref()
                .and_then(|a| fields::word(a, l::PLOT_ACTIONS_ENABLED))
                .is_some_and(|e| e != 0),
            plot_actions_set: actions
                .as_ref()
                .and_then(|a| fields::word(a, l::PLOT_ACTIONS_CURRENT_SET))
                .map_or(0, i32::from),
            world_map: map,
            plot_destinations: journal.destinations,
            journal_groups: journal.groups,
            journal_conversations: journal.conversations,
            journal_marked: journal.marked,
            journal_story_text: journal.story_text,
            journal_story_text_string: journal.story_text_string,
            ambient_dialogs: s
                .structs(l::AMBIENT_DIALOG_LIST)
                .iter()
                .map(|a| SavedBark {
                    owner: fields::dword(a, l::AMBIENT_DIALOG_OWNER).unwrap_or(0),
                    speaker: fields::dword(a, l::AMBIENT_DIALOG_SPEAKER).unwrap_or(0),
                    conversation: fields::text(a, l::AMBIENT_DIALOG_RES_REF).unwrap_or_default(),
                    line: fields::dword(a, l::AMBIENT_DIALOG_LINE).unwrap_or(0),
                })
                .collect(),
        }
    }
}
