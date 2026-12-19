//! The plots and the journal: the plot manager's flags (`PLMR`, the party's 16400: every plot the game knows, by GUID,
//! read by 0x0075E300) and the journal (`JRNL`, the campaign's 16504), read by `Journal::ReadFromSave` (0x006F7290) in
//! the order the groups, the active quests (AddPlot), the completed ones (AddPlot with completed forced, then
//! CompletePlot), the orphans, the plot destinations, the conversations (in reverse list order), the story text, and
//! last the marked quest (SetActivePlot with 16510, at 0x006F81F5, which finds the entry of that resref or none).
//!
//! A value a quest or another of the journal's structs lacks is the loader's own default, 0 or empty; a string
//! reference none where the field is absent.

use super::fields;
use super::labels as l;
use crate::gff4::Struct;
use crate::plot::LocalisedString;

/// The plot manager's flags of one plot (`PLEN`): its GUID (32 hexadecimal digits) and its four words of 32 flags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedPlot {
    pub guid: String,
    pub words: [u32; 4],
}

impl SavedPlot {
    fn read(s: &Struct<'_>) -> Self {
        let mut words = [0; 4];
        for (word, label) in words.iter_mut().zip(l::PLOT_FLAGS1..) {
            *word = fields::dword(s, label).unwrap_or(0);
        }
        Self {
            guid: fields::text(s, l::PLOT_GUID).unwrap_or_default(),
            words,
        }
    }
}

/// The plot manager's plots (16401) and the journal's unread codex entries (16521, wide strings as the plot manager
/// writes them, 0x0075CE00).
pub(super) fn plot_manager(s: &Struct<'_>) -> (Vec<SavedPlot>, Vec<String>) {
    let plots = s.map_structs(l::PLOT_LIST, SavedPlot::read);
    (plots, s.strings(l::JOURNAL_UNREAD_CODEX_LIST))
}

/// A journal entry (`QEST`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedQuest {
    /// Its plot's resref (16510).
    pub resref: String,
    /// Its parent plot (16509).
    pub parent: String,
    pub group: String,
    pub completed: bool,
    /// The title's and the text's string references (16507, 16508), none where the field is absent.
    pub title: Option<u32>,
    pub text: Option<u32>,
    /// The title's and the text's own strings, "" for none: what each field carries beside its string reference
    /// (`Journal::ReadFromSave` 0x006F7290 reads each `LocString` whole, `Journal::WriteToSave` 0x006ED770 writes it
    /// back so). An own text that is empty is not kept apart from none.
    pub title_string: String,
    pub text_string: String,
    /// The Updated flag (changed since the player last looked; 16540).
    pub updated: bool,
    /// The tag of the area the quest sends the player to (16512); none where absent or empty.
    pub area: Option<String>,
    /// The quest's offer (16541, the entry's +0x180): read where not unset (Journal.cpp:2810); none where absent,
    /// unset or empty.
    pub offer_id: Option<String>,
}

impl SavedQuest {
    fn read(s: &Struct<'_>) -> Self {
        let nonempty = |t: Option<String>| t.filter(|t| !t.is_empty());
        let (title, title_string) = loc_string(s, l::JOURNAL_TITLE);
        let (text, text_string) = loc_string(s, l::JOURNAL_TEXT);
        Self {
            resref: fields::text(s, l::JOURNAL_RES_REF).unwrap_or_default(),
            parent: fields::text(s, l::JOURNAL_PARENT_PLOT).unwrap_or_default(),
            group: fields::text(s, l::JOURNAL_QUEST_GROUP).unwrap_or_default(),
            completed: fields::flag(s, l::JOURNAL_QUEST_COMPLETED).unwrap_or(false),
            title,
            text,
            title_string,
            text_string,
            updated: fields::flag(s, l::JOURNAL_QUEST_UPDATED).unwrap_or(false),
            area: nonempty(fields::text(s, l::JOURNAL_AREA_TAG)),
            offer_id: nonempty(fields::unset_aware(s, l::JOURNAL_OFFER_ID, fields::text)),
        }
    }

    fn list(s: &Struct<'_>, label: u32) -> Vec<Self> {
        s.map_structs(label, Self::read)
    }
}

/// A `LocString` field as the journal's load takes one (`Gff4::BlockRef::GetTlkString` 0x00630880, which reads the
/// string reference and the text of the field's own together): the string reference, none where the struct lacks the
/// field, and the own text, "" where the field has none.
fn loc_string(s: &Struct<'_>, label: u32) -> (Option<u32>, String) {
    LocalisedString::of(s, label).map_or_else(|| (None, String::new()), |loc| (Some(loc.strref), loc.text))
}

/// A group of the journal's PlotGroups (16525), added on a load by `Journal::AddPlotGroup` (0x006F7290, 0x006F73B0).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedJournalGroup {
    pub resref: String,
    /// The group's Priority (+0xD4, 16529).
    pub priority: u16,
    /// Whether it is open in the current list (+0xB4, 16527) and in the completed one (+0xC4, 16528).
    pub open_in_current: bool,
    pub open_in_completed: bool,
}

/// The journal's fields of the campaign, as [`super::campaign::SavedCampaign`] holds them.
#[derive(Default)]
pub(super) struct Journal {
    pub active: Vec<SavedQuest>,
    pub completed: Vec<SavedQuest>,
    /// The orphans (16522): parts `AddEntry` filed before their quest was in the journal.
    pub orphans: Vec<SavedQuest>,
    pub marked: String,
    pub story_text: Option<u32>,
    /// The story text's own string (16511 read whole, at the end of `Journal::ReadFromSave` 0x006F7290), "" for none.
    pub story_text_string: String,
    pub destinations: Vec<(String, Vec<String>)>,
    pub conversations: Vec<Vec<[u32; 3]>>,
    pub groups: Vec<SavedJournalGroup>,
}

pub(super) fn read(s: &Struct<'_>) -> Journal {
    let (story_text, story_text_string) = loc_string(s, l::JOURNAL_STORY_TEXT);
    Journal {
        active: SavedQuest::list(s, l::JOURNAL_ACTIVE_LIST),
        completed: SavedQuest::list(s, l::JOURNAL_COMPLETE_LIST),
        orphans: SavedQuest::list(s, l::JOURNAL_ORPHAN_LIST),
        marked: fields::text(s, l::JOURNAL_RES_REF).unwrap_or_default(),
        story_text,
        story_text_string,
        destinations: s.map_structs(l::JOURNAL_PLOT_DESTINATION_LIST, |d| {
            (
                fields::text(d, l::JOURNAL_PLOT_DESTINATION_TAG).unwrap_or_default(),
                d.strings(l::JOURNAL_PLOT_DESTINATION_GUID_LIST),
            )
        }),
        conversations: s.map_structs(l::JOURNAL_CONVERSATION_LIST, |c| {
            c.map_structs(l::JOURNAL_CONVERSATION_LINE_LIST, |line| {
                [
                    fields::dword(line, l::JOURNAL_CONVERSATION_LINE_SPEAKER).unwrap_or(0),
                    fields::dword(line, l::JOURNAL_CONVERSATION_LINE_TEXT).unwrap_or(0),
                    u32::from(fields::byte(line, l::JOURNAL_CONVERSATION_LINE_REPLY).unwrap_or(0)),
                ]
            })
        }),
        groups: s.map_structs(l::JOURNAL_GROUP_LIST, |g| SavedJournalGroup {
            resref: fields::text(g, l::JOURNAL_GROUP_RES_REF).unwrap_or_default(),
            priority: fields::word(g, l::JOURNAL_GROUP_PRIORITY).unwrap_or(0),
            open_in_current: fields::flag(g, l::JOURNAL_GROUP_OPEN_IN_CURRENT).unwrap_or(false),
            open_in_completed: fields::flag(g, l::JOURNAL_GROUP_OPEN_IN_COMPLETED).unwrap_or(false),
        }),
    }
}
