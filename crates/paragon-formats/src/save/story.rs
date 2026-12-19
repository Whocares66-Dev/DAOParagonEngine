//! The story so far (the top struct's 16008, `SSF1`): the records the game appends to the save it holds in memory while
//! it is played, which a save writes with the rest of the tree and a load reads back with it (the tree is the file's,
//! `SaveGame::ParseData` 0x006488A0; a new game's is made empty, `SaveGame::CreateFile` 0x006489A0). Two lists:
//! - the events (16970, `SSFE` each), one for each `LOGSTORYEVENT` (`SaveGame::ForScript_LogStoryEvent` 0x00643BF0);
//! - the level-ups (16975, `SSFL` each), one for each new level of the hero (`SaveGame::RecordStorySoFarLevelUp`
//!   0x00646740), with its attributes (`SSFA`), its equipment (`SEQP`) and each item's properties (`SSFI`).
//!
//! The templates are `SaveGame::BuildStorySoFarTemplate` (0x00648460), `BuildStoryEventTemplate` (0x00647A60) and
//! `BuildStoryLevelUpTemplate` (0x00647B40): every list of structs holds them in place, every number list is of U32.
//!
//! A save writes the story with the rest of its tree (`write::story`).

use super::fields;
use super::labels as l;
use crate::gff4::Struct;

/// An event of the story (`SSFE`), as `ForScript_LogStoryEvent` (0x00643BF0) sets it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct StoryEvent {
    /// SavegameStorySoFarEventID (16971).
    pub id: u32,
    /// SavegameStorySoFarGameTime (16972): the play time's whole seconds at the log.
    pub play_time: u32,
    /// SavegameStorySoFarUTC (16973): the time of the log, seconds since 1970.
    pub logged_at: u64,
    /// SavegameStorySoFarScreenshot (16974), empty for script events (0x00666E13).
    pub screenshot: String,
}

/// An item of a level-up's equipment (`SEQP`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct StoryItem {
    /// SavegameStorySoFarEquipmentSlotID (16991).
    pub slot: u32,
    /// SavegameStorySoFarEquipmentResRef (16992) holds the item's tag (+0xB8).
    pub resref: String,
    /// SavegameStorySoFarEquipmentStackSize (16993).
    pub stack: i32,
    /// SavegameStorySoFarItemData (16996): each property (16994) and its power (16995), including runes
    /// (`CollectProperties` 0x00756950 and `SumPropertyPower` 0x007556D0).
    pub properties: Vec<(u32, u32)>,
}

/// A level-up of the hero (`SSFL`), as `RecordStorySoFarLevelUp` (0x00646740) sets it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct StoryLevelUp {
    /// SavegameStorySoFarEventID (16971), GameTime (16972) and UTC (16973), as an event's.
    pub id: u32,
    pub play_time: u32,
    pub logged_at: u64,
    /// SavegameStorySoFarArea (16976).
    pub area: String,
    /// SavegameStorySoFarLevel (16977), Money (16978), CurrentHealth (16979), TotalHealth (16980), CurrentStamina
    /// (16981), TotalStamina (16982) and CurrentXP (16983).
    pub level: i32,
    pub money: i32,
    pub current_health: i32,
    pub total_health: i32,
    pub current_stamina: i32,
    pub total_stamina: i32,
    pub current_xp: i32,
    /// SavegameStorySoFarSpellList (16984), TalentList (16985) and SkillList (16986) hold ability ids
    /// of types 2, 1 and 3 respectively (`GetAbilityVector` 0x007199D0).
    pub spells: Vec<u32>,
    pub talents: Vec<u32>,
    pub skills: Vec<u32>,
    /// SavegameStorySoFarAttributeList (16987): each attribute's base (16988) and modifier (16989).
    pub attributes: Vec<(i32, i32)>,
    /// SavegameStorySoFarEquipmentList (16990).
    pub equipment: Vec<StoryItem>,
}

/// The story so far of a save (16008).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct StorySoFar {
    pub events: Vec<StoryEvent>,
    pub level_ups: Vec<StoryLevelUp>,
}

/// A number the save's struct lacks reads 0, a text "": the default `GetDword` (0x0047C8E0) and the string getters
/// give.
fn dword(s: &Struct<'_>, label: u32) -> u32 {
    fields::dword(s, label).unwrap_or(0)
}

fn int(s: &Struct<'_>, label: u32) -> i32 {
    fields::int(s, label).unwrap_or(0)
}

fn text(s: &Struct<'_>, label: u32) -> String {
    fields::text(s, label).unwrap_or_default()
}

impl StoryEvent {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            id: dword(s, l::STORY_SO_FAR_EVENT_ID),
            play_time: dword(s, l::STORY_SO_FAR_GAME_TIME),
            logged_at: s.u64(l::STORY_SO_FAR_UTC).unwrap_or(0),
            screenshot: text(s, l::STORY_SO_FAR_SCREENSHOT),
        }
    }
}

impl StoryItem {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            slot: dword(s, l::STORY_SO_FAR_EQUIPMENT_SLOT_ID),
            resref: text(s, l::STORY_SO_FAR_EQUIPMENT_RES_REF),
            stack: int(s, l::STORY_SO_FAR_EQUIPMENT_STACK_SIZE),
            properties: s.map_structs(l::STORY_SO_FAR_ITEM_DATA, |p| {
                (
                    dword(p, l::STORY_SO_FAR_ITEM_PROPERTY),
                    dword(p, l::STORY_SO_FAR_ITEM_POWER),
                )
            }),
        }
    }
}

impl StoryLevelUp {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            id: dword(s, l::STORY_SO_FAR_EVENT_ID),
            play_time: dword(s, l::STORY_SO_FAR_GAME_TIME),
            logged_at: s.u64(l::STORY_SO_FAR_UTC).unwrap_or(0),
            area: text(s, l::STORY_SO_FAR_AREA),
            level: int(s, l::STORY_SO_FAR_LEVEL),
            money: int(s, l::STORY_SO_FAR_MONEY),
            current_health: int(s, l::STORY_SO_FAR_CURRENT_HEALTH),
            total_health: int(s, l::STORY_SO_FAR_TOTAL_HEALTH),
            current_stamina: int(s, l::STORY_SO_FAR_CURRENT_STAMINA),
            total_stamina: int(s, l::STORY_SO_FAR_TOTAL_STAMINA),
            current_xp: int(s, l::STORY_SO_FAR_CURRENT_XP),
            spells: s.numbers(l::STORY_SO_FAR_SPELL_LIST),
            talents: s.numbers(l::STORY_SO_FAR_TALENT_LIST),
            skills: s.numbers(l::STORY_SO_FAR_SKILL_LIST),
            attributes: s.map_structs(l::STORY_SO_FAR_ATTRIBUTE_LIST, |a| {
                (
                    int(a, l::STORY_SO_FAR_ATTRIBUTE_BASE),
                    int(a, l::STORY_SO_FAR_ATTRIBUTE_MODIFIER),
                )
            }),
            equipment: s.map_structs(l::STORY_SO_FAR_EQUIPMENT_LIST, StoryItem::read),
        }
    }
}

impl StorySoFar {
    /// The story so far of a save's top struct; empty where the struct has none (`GetStorySoFarStruct` 0x006431B0
    /// answers no struct, and nothing is recorded into it).
    pub fn read(top: &Struct<'_>) -> Self {
        top.child(l::STORY_SO_FAR).map_or_else(Self::default, |s| Self {
            events: s.map_structs(l::STORY_SO_FAR_EVENT_LIST, StoryEvent::read),
            level_ups: s.map_structs(l::STORY_SO_FAR_LEVEL_UP_LIST, StoryLevelUp::read),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::File;

    use crate::save::{Save, write::write_save};

    fn story() -> StorySoFar {
        StorySoFar {
            events: vec![
                StoryEvent {
                    id: 443_759,
                    play_time: 16,
                    logged_at: 1_796_412_572,
                    screenshot: String::new(),
                },
                StoryEvent {
                    id: 270_937,
                    play_time: 18,
                    logged_at: 1_796_412_574,
                    screenshot: "shot".into(),
                },
            ],
            level_ups: vec![StoryLevelUp {
                id: 100_001,
                play_time: 13,
                logged_at: 1_796_412_569,
                area: "Ostagar".into(),
                level: 1,
                money: 0,
                current_health: 90,
                total_health: 90,
                current_stamina: 100,
                total_stamina: 100,
                current_xp: 0,
                spells: Vec::new(),
                talents: vec![4020, 603, 100_075, 6],
                skills: vec![4001, 4002],
                attributes: vec![(12, 0), (18, 0), (12, 0), (11, 0), (16, 0), (10, 0)],
                equipment: vec![
                    StoryItem {
                        slot: 0,
                        resref: "gen_im_wep_mel_dag_dag".into(),
                        stack: 1,
                        properties: Vec::new(),
                    },
                    StoryItem {
                        slot: 4,
                        resref: "gen_im_arm_cht_lgt_ltr".into(),
                        stack: 1,
                        properties: vec![(1004, 3), (6, 1)],
                    },
                ],
            }],
        }
    }

    // Exercise the same serializer as Save::write_original.
    fn with_story() -> Vec<u8> {
        write_save(&Save {
            story: Some(story()),
            ..Default::default()
        })
    }

    /// The event and level-up lists recorded by 0x00643BF0 and 0x00646740 keep their order and nested items.
    #[test]
    fn a_story_written_reads_back_whole() {
        let bytes = with_story();
        assert_eq!(Save::parse(&bytes).unwrap().story, Some(story()));
    }

    /// Empty number and struct lists in original saves are null. Gff4::Block::SetString
    /// (0x00478A40) includes the NUL in a string's UTF-16 unit count.
    #[test]
    fn empty_story_lists_are_null_and_item_names_include_the_terminator() {
        let written = with_story();
        let file = File::parse(&written).unwrap();
        let held = file.root().unwrap().child(l::STORY_SO_FAR).unwrap();
        let level_up = held.structs(l::STORY_SO_FAR_LEVEL_UP_LIST)[0];
        assert!(!level_up.has_list(l::STORY_SO_FAR_SPELL_LIST), "no spells: a null list");
        let dagger = level_up.structs(l::STORY_SO_FAR_EQUIPMENT_LIST)[0];
        assert!(
            !dagger.has_list(l::STORY_SO_FAR_ITEM_DATA),
            "no properties: a null list"
        );
        let resref = dagger.field(l::STORY_SO_FAR_EQUIPMENT_RES_REF).unwrap().offset as usize;
        let word = |at: usize| u32::from_le_bytes(written[at..at + 4].try_into().unwrap());
        let text = file.data_offset() + word(dagger.offset() + resref) as usize;
        let count = word(text) as usize;
        assert_eq!(count, "gen_im_wep_mel_dag_dag".len() + 1);
        let end = text + 4 + 2 * count;
        assert_eq!(&written[end - 2..end], &[0, 0]);
    }

    /// Gff4::FlatFile::AppendData (0x00A2B800) fills every new byte with 0xFF. The four fields
    /// of an SSFE record occupy its first 20 bytes, leaving four padding bytes in each list element.
    #[test]
    fn story_event_padding_keeps_the_gff4_fill_byte() {
        let bytes = with_story();
        let file = File::parse(&bytes).unwrap();
        let held = file.root().unwrap().child(l::STORY_SO_FAR).unwrap();
        let events = held.structs(l::STORY_SO_FAR_EVENT_LIST);
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].offset() - events[0].offset(), 24);
        for event in events {
            assert_eq!(&bytes[event.offset() + 20..event.offset() + 24], &[0xFF; 4]);
        }
    }

    /// ForScript_LogStoryEvent (0x00643BF0) always sets the screenshot field, even for an empty name.
    /// Block::SetString (0x00478A40) allocates one unit for its NUL. A null offset would mark it unset.
    #[test]
    fn empty_story_screenshot_is_a_counted_string() {
        let bytes = with_story();
        let file = File::parse(&bytes).unwrap();
        let held = file.root().unwrap().child(l::STORY_SO_FAR).unwrap();
        let event = held.structs(l::STORY_SO_FAR_EVENT_LIST)[0];
        assert!(!event.is_unset(l::STORY_SO_FAR_SCREENSHOT));
        let slot = event.offset() + event.field(l::STORY_SO_FAR_SCREENSHOT).unwrap().offset as usize;
        let text = file.data_offset() + u32::from_le_bytes(bytes[slot..slot + 4].try_into().unwrap()) as usize;
        assert_eq!(&bytes[text..text + 6], &[1, 0, 0, 0, 0, 0]);
    }
}
