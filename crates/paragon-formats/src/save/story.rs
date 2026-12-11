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
//! [`write`] lays a story over a save's bytes: a list that reads otherwise from the file is written anew at the end of
//! the data and its slot pointed at it, the old list left where it lies, unreferenced, as DAOLib's `Gff4::Editor` grows
//! a file (`Extend`, `SetList`). A list that reads as given is not touched, so a story read from a file and written
//! back over it gives the file byte for byte.

use super::fields;
use super::labels as l;
use crate::bytes::ReadError;
use crate::gff4::{File, LIST, NULL, STRUCT, Struct, Template, Type};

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
    /// SavegameStorySoFarScreenshot (16974).
    pub screenshot: String,
}

/// An item of a level-up's equipment (`SEQP`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct StoryItem {
    /// SavegameStorySoFarEquipmentSlotID (16991).
    pub slot: u32,
    /// SavegameStorySoFarEquipmentResRef (16992).
    pub resref: String,
    /// SavegameStorySoFarEquipmentStackSize (16993).
    pub stack: i32,
    /// SavegameStorySoFarItemData (16996): each property (16994) and its power (16995).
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
    /// SavegameStorySoFarSpellList (16984), TalentList (16985) and SkillList (16986): ability ids.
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
            id: dword(s, l::SSF_EVENT_ID),
            play_time: dword(s, l::SSF_GAME_TIME),
            logged_at: s.u64(l::SSF_UTC).unwrap_or(0),
            screenshot: text(s, l::SSF_SCREENSHOT),
        }
    }
}

impl StoryItem {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            slot: dword(s, l::SSF_EQUIPMENT_SLOT_ID),
            resref: text(s, l::SSF_EQUIPMENT_RESREF),
            stack: int(s, l::SSF_EQUIPMENT_STACK_SIZE),
            properties: s
                .structs(l::SSF_ITEM_DATA)
                .iter()
                .map(|p| (dword(p, l::SSF_ITEM_PROPERTY), dword(p, l::SSF_ITEM_POWER)))
                .collect(),
        }
    }
}

impl StoryLevelUp {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            id: dword(s, l::SSF_EVENT_ID),
            play_time: dword(s, l::SSF_GAME_TIME),
            logged_at: s.u64(l::SSF_UTC).unwrap_or(0),
            area: text(s, l::SSF_AREA),
            level: int(s, l::SSF_LEVEL),
            money: int(s, l::SSF_MONEY),
            current_health: int(s, l::SSF_CURRENT_HEALTH),
            total_health: int(s, l::SSF_TOTAL_HEALTH),
            current_stamina: int(s, l::SSF_CURRENT_STAMINA),
            total_stamina: int(s, l::SSF_TOTAL_STAMINA),
            current_xp: int(s, l::SSF_CURRENT_XP),
            spells: s.numbers(l::SSF_SPELL_LIST),
            talents: s.numbers(l::SSF_TALENT_LIST),
            skills: s.numbers(l::SSF_SKILL_LIST),
            attributes: s
                .structs(l::SSF_ATTRIBUTE_LIST)
                .iter()
                .map(|a| (int(a, l::SSF_ATTRIBUTE_BASE), int(a, l::SSF_ATTRIBUTE_MODIFIER)))
                .collect(),
            equipment: s.structs(l::SSF_EQUIPMENT_LIST).iter().map(StoryItem::read).collect(),
        }
    }
}

impl StorySoFar {
    /// The story so far of a save's top struct; empty where the struct has none (`GetStorySoFarStruct` 0x006431B0
    /// answers no struct, and nothing is recorded into it).
    pub fn read(top: &Struct<'_>) -> Self {
        top.child(l::STORY_SO_FAR).map_or_else(Self::default, |s| Self {
            events: s.structs(l::SSF_EVENT_LIST).iter().map(StoryEvent::read).collect(),
            level_ups: s.structs(l::SSF_LEVEL_UP_LIST).iter().map(StoryLevelUp::read).collect(),
        })
    }
}

/// `bytes`, a save's file, with its story so far made `story`: each of its two lists that reads otherwise than
/// `story`'s written anew (the module's head says how); a file whose lists read as `story`'s comes back byte for byte.
/// A file whose top struct has no story-so-far struct comes back as it is, as the exe's recorders write nothing where
/// `GetStorySoFarStruct` (0x006431B0) finds none. An error for bytes that are no GFF4 or have no top struct.
pub fn write(bytes: &[u8], story: &StorySoFar) -> Result<Vec<u8>, ReadError> {
    let file = File::parse(bytes)?;
    let top = file.root().ok_or(ReadError {
        at: 20,
        what: "a saved game with no struct",
    })?;
    let Some(held) = top.child(l::STORY_SO_FAR) else {
        return Ok(bytes.to_vec());
    };
    let read = StorySoFar::read(&top);
    let at = At {
        template: held.template_index(),
        at: held.offset(),
    };
    let mut out = Grown {
        file: &file,
        bytes: bytes.to_vec(),
    };
    if read.events != story.events {
        let elements = out.structs(at, l::SSF_EVENT_LIST, story.events.len());
        for (e, at) in story.events.iter().zip(elements) {
            out.scalar(at, l::SSF_EVENT_ID, Scalar::U32(e.id));
            out.scalar(at, l::SSF_GAME_TIME, Scalar::U32(e.play_time));
            out.scalar(at, l::SSF_UTC, Scalar::U64(e.logged_at));
            out.string(at, l::SSF_SCREENSHOT, &e.screenshot);
        }
    }
    if read.level_ups != story.level_ups {
        let elements = out.structs(at, l::SSF_LEVEL_UP_LIST, story.level_ups.len());
        for (u, at) in story.level_ups.iter().zip(elements) {
            out.level_up(at, u);
        }
    }
    Ok(out.bytes)
}

/// A struct being written: its template's index among the file's and its place in the bytes.
#[derive(Clone, Copy)]
struct At {
    template: usize,
    at: usize,
}

/// A number set over a field of exactly its type: `Gff4::BlockRef::SetUInt32` (0x00478420) writes only into a field
/// whose type is U32, and its kin only into theirs.
#[derive(Clone, Copy)]
enum Scalar {
    U32(u32),
    I32(i32),
    U64(u64),
}

impl Scalar {
    fn kind(self) -> Type {
        match self {
            Self::U32(_) => Type::U32,
            Self::I32(_) => Type::S32,
            Self::U64(_) => Type::U64,
        }
    }
}

/// What a value appended to the data starts on: a word, as the values of the story in the engine's own saves do (a
/// string's units are followed by bytes of [`FILL`] to the next word).
const WORD: usize = 4;
/// What a byte of a fresh struct or of the padding after a value is: the engine's writer fills both with 0xFF, so a
/// field no setter reaches reads unset (`IsFieldUnset` 0x004DB240), as the struct's padding in its saves does.
const FILL: u8 = 0xFF;
/// The end every string the engine writes keeps in its count: an `ECString`'s terminating NUL (a save's empty string is
/// one unit, the NUL).
const STRING_END: u16 = 0;

/// A save's bytes grown at the end of the data (which runs to the end of the file), the [`File`] read from them before
/// any was appended: its templates and places stand for the bytes it read.
struct Grown<'f> {
    file: &'f File<'f>,
    bytes: Vec<u8>,
}

impl Grown<'_> {
    fn template(&self, s: At) -> &Template {
        &self.file.templates()[s.template]
    }

    /// A field of the struct's template, and its slot's place.
    fn field(&self, s: At, label: u32) -> Option<(crate::gff4::Field, usize)> {
        let f = *self.template(s).find(label)?;
        Some((f, s.at + f.offset as usize))
    }

    /// Room for `len` bytes at the end of the data, from the next word, every byte [`FILL`]; its place.
    fn append(&mut self, len: usize) -> usize {
        while !(self.bytes.len() - self.file.data_offset()).is_multiple_of(WORD) {
            self.bytes.push(FILL);
        }
        let at = self.bytes.len();
        self.bytes.resize(at + len, FILL);
        at
    }

    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.bytes[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// A slot pointed at a place of the data, or at none ([`NULL`]).
    fn point(&mut self, slot: usize, to: Option<usize>) {
        let offset = to.map_or(NULL, |at| (at - self.file.data_offset()) as u32);
        self.put(slot, &offset.to_le_bytes());
    }

    fn scalar(&mut self, s: At, label: u32, value: Scalar) {
        let Some((f, slot)) = self.field(s, label) else {
            return;
        };
        if f.flags != 0 || f.kind != value.kind() as u16 {
            return;
        }
        match value {
            Scalar::U32(v) => self.put(slot, &v.to_le_bytes()),
            Scalar::I32(v) => self.put(slot, &v.to_le_bytes()),
            Scalar::U64(v) => self.put(slot, &v.to_le_bytes()),
        }
    }

    /// A string field pointed at the text appended: its count of UTF-16 units, the NUL counted, then the units.
    fn string(&mut self, s: At, label: u32, text: &str) {
        let Some((f, slot)) = self.field(s, label) else {
            return;
        };
        if f.flags & (LIST | STRUCT) != 0 || f.kind != Type::String as u16 {
            return;
        }
        let units: Vec<u16> = text.encode_utf16().chain([STRING_END]).collect();
        let at = self.append(4 + 2 * units.len());
        self.put(at, &(units.len() as u32).to_le_bytes());
        for (i, unit) in units.iter().enumerate() {
            self.put(at + 4 + 2 * i, &unit.to_le_bytes());
        }
        self.point(slot, Some(at));
    }

    /// A list of U32 pointed at the values appended; at none for no values, as the engine's saves hold an empty one.
    fn dwords(&mut self, s: At, label: u32, values: &[u32]) {
        let Some((f, slot)) = self.field(s, label) else {
            return;
        };
        if f.flags != LIST || f.kind != Type::U32 as u16 {
            return;
        }
        if values.is_empty() {
            self.point(slot, None);
            return;
        }
        let at = self.append(4 + 4 * values.len());
        self.put(at, &(values.len() as u32).to_le_bytes());
        for (i, v) in values.iter().enumerate() {
            self.put(at + 4 + 4 * i, &v.to_le_bytes());
        }
        self.point(slot, Some(at));
    }

    /// A list of structs held in place pointed at `count` fresh ones appended, which it answers in order; at none for
    /// no structs. None is made for a field that is no such list.
    fn structs(&mut self, s: At, label: u32, count: usize) -> Vec<At> {
        let Some((f, slot)) = self.field(s, label) else {
            return Vec::new();
        };
        let template = f.kind as usize;
        let size = match self.file.templates().get(template) {
            Some(t) if f.flags == LIST | STRUCT => t.size as usize,
            _ => return Vec::new(),
        };
        if count == 0 {
            self.point(slot, None);
            return Vec::new();
        }
        let at = self.append(4 + size * count);
        self.put(at, &(count as u32).to_le_bytes());
        self.point(slot, Some(at));
        (0..count)
            .map(|i| At {
                template,
                at: at + 4 + i * size,
            })
            .collect()
    }

    /// A level-up's fields set into its fresh struct, then what it points at, in its template's order: the area's text,
    /// the three ability lists, the attributes and the equipment, each item's text and its properties after it.
    fn level_up(&mut self, at: At, u: &StoryLevelUp) {
        self.scalar(at, l::SSF_EVENT_ID, Scalar::U32(u.id));
        self.scalar(at, l::SSF_GAME_TIME, Scalar::U32(u.play_time));
        self.scalar(at, l::SSF_UTC, Scalar::U64(u.logged_at));
        for (label, v) in [
            (l::SSF_LEVEL, u.level),
            (l::SSF_MONEY, u.money),
            (l::SSF_CURRENT_HEALTH, u.current_health),
            (l::SSF_TOTAL_HEALTH, u.total_health),
            (l::SSF_CURRENT_STAMINA, u.current_stamina),
            (l::SSF_TOTAL_STAMINA, u.total_stamina),
            (l::SSF_CURRENT_XP, u.current_xp),
        ] {
            self.scalar(at, label, Scalar::I32(v));
        }
        self.string(at, l::SSF_AREA, &u.area);
        self.dwords(at, l::SSF_SPELL_LIST, &u.spells);
        self.dwords(at, l::SSF_TALENT_LIST, &u.talents);
        self.dwords(at, l::SSF_SKILL_LIST, &u.skills);
        let attributes = self.structs(at, l::SSF_ATTRIBUTE_LIST, u.attributes.len());
        for (&(base, modifier), a) in u.attributes.iter().zip(attributes) {
            self.scalar(a, l::SSF_ATTRIBUTE_BASE, Scalar::I32(base));
            self.scalar(a, l::SSF_ATTRIBUTE_MODIFIER, Scalar::I32(modifier));
        }
        let items = self.structs(at, l::SSF_EQUIPMENT_LIST, u.equipment.len());
        for (item, i) in u.equipment.iter().zip(items) {
            self.scalar(i, l::SSF_EQUIPMENT_SLOT_ID, Scalar::U32(item.slot));
            self.scalar(i, l::SSF_EQUIPMENT_STACK_SIZE, Scalar::I32(item.stack));
            self.string(i, l::SSF_EQUIPMENT_RESREF, &item.resref);
            let properties = self.structs(i, l::SSF_ITEM_DATA, item.properties.len());
            for (&(property, power), p) in item.properties.iter().zip(properties) {
                self.scalar(p, l::SSF_ITEM_PROPERTY, Scalar::U32(property));
                self.scalar(p, l::SSF_ITEM_POWER, Scalar::U32(power));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A template as the test lays it out: its label, its fields (label, type word, offset) and its size.
    type Shape = (&'static [u8; 4], &'static [(u32, u32, u32)], u32);

    /// The story's templates as the engine's builders make them (0x00648460, 0x00647A60, 0x00647B40), each field at the
    /// offset an original save gives it, under a top struct that holds the `SSF1` in place.
    const TEMPLATES: [Shape; 7] = [
        (b"\0\0\0\0", &[(l::STORY_SO_FAR, 0x4000_0001, 0)], 8),
        (
            b"SSF1",
            &[
                (l::SSF_EVENT_LIST, 0xC000_0002, 0),
                (l::SSF_LEVEL_UP_LIST, 0xC000_0003, 4),
            ],
            8,
        ),
        (
            b"SSFE",
            &[
                (l::SSF_EVENT_ID, 4, 8),
                (l::SSF_GAME_TIME, 4, 12),
                (l::SSF_UTC, 6, 0),
                (l::SSF_SCREENSHOT, 14, 16),
            ],
            24,
        ),
        (
            b"SSFL",
            &[
                (l::SSF_EVENT_ID, 4, 8),
                (l::SSF_GAME_TIME, 4, 12),
                (l::SSF_UTC, 6, 0),
                (l::SSF_AREA, 14, 16),
                (l::SSF_LEVEL, 5, 20),
                (l::SSF_MONEY, 5, 24),
                (l::SSF_CURRENT_HEALTH, 5, 28),
                (l::SSF_TOTAL_HEALTH, 5, 32),
                (l::SSF_CURRENT_STAMINA, 5, 36),
                (l::SSF_TOTAL_STAMINA, 5, 40),
                (l::SSF_CURRENT_XP, 5, 44),
                (l::SSF_SPELL_LIST, 0x8000_0004, 48),
                (l::SSF_TALENT_LIST, 0x8000_0004, 52),
                (l::SSF_SKILL_LIST, 0x8000_0004, 56),
                (l::SSF_ATTRIBUTE_LIST, 0xC000_0004, 60),
                (l::SSF_EQUIPMENT_LIST, 0xC000_0005, 64),
            ],
            72,
        ),
        (
            b"SSFA",
            &[(l::SSF_ATTRIBUTE_BASE, 5, 0), (l::SSF_ATTRIBUTE_MODIFIER, 5, 4)],
            8,
        ),
        (
            b"SEQP",
            &[
                (l::SSF_EQUIPMENT_SLOT_ID, 4, 0),
                (l::SSF_EQUIPMENT_RESREF, 14, 4),
                (l::SSF_EQUIPMENT_STACK_SIZE, 5, 8),
                (l::SSF_ITEM_DATA, 0xC000_0006, 12),
            ],
            16,
        ),
        (b"SSFI", &[(l::SSF_ITEM_PROPERTY, 4, 0), (l::SSF_ITEM_POWER, 4, 4)], 8),
    ];

    /// A save as a new game's tree is (`CreateFile` 0x006489A0): the story's templates and a top struct whose two lists
    /// are null. With `story` false the top struct has no story-so-far field.
    fn blank(story: bool) -> Vec<u8> {
        /// The bytes before the template table: the signature, version, platform, type, type version, count and data
        /// offset.
        const HEADER: usize = 28;
        /// A top struct with no field.
        const BARE: [Shape; 1] = [(b"\0\0\0\0", &[], 0)];
        let templates: Vec<Shape> = if story { TEMPLATES.to_vec() } else { BARE.to_vec() };
        let fields_at = HEADER + 16 * templates.len();
        let field_count: usize = templates.iter().map(|t| t.1.len()).sum();
        let data = fields_at + 12 * field_count;
        let mut out = Vec::new();
        out.extend_from_slice(b"GFF V4.0PC  SAVEV1.1");
        out.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data as u32).to_le_bytes());
        let mut next = fields_at;
        for (label, fields, size) in &templates {
            out.extend_from_slice(*label);
            out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
            let offset = if fields.is_empty() { NULL } else { next as u32 };
            out.extend_from_slice(&offset.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            next += 12 * fields.len();
        }
        for (_, fields, _) in &templates {
            for (label, word, offset) in *fields {
                for v in [label, word, offset] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        assert_eq!(out.len(), data);
        out.extend_from_slice(&[FILL; 8]);
        out
    }

    fn read(bytes: &[u8]) -> StorySoFar {
        let file = File::parse(bytes).expect("a GFF4");
        StorySoFar::read(&file.root().expect("a top struct"))
    }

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

    /// The story's list slots in the top struct: the events' and the level-ups'.
    fn slots(bytes: &[u8]) -> (u32, u32) {
        let file = File::parse(bytes).unwrap();
        let held = file.root().unwrap().child(l::STORY_SO_FAR).unwrap();
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        (word(held.offset()), word(held.offset() + 4))
    }

    /// A new game's tree holds no record; the events and level-ups the recorders appended (0x00643BF0, 0x00646740) are
    /// what a save written with them reads back, field for field and in order.
    #[test]
    fn a_story_written_reads_back_whole() {
        let blank = blank(true);
        assert_eq!(read(&blank), StorySoFar::default());
        let written = write(&blank, &story()).expect("written");
        assert_eq!(read(&written), story());
    }

    /// A save whose story is written back as it reads is the same bytes: a load and a save with no record added change
    /// nothing of the file (the saves' requirement, byte for byte).
    #[test]
    fn a_story_written_over_its_own_file_is_the_same_bytes() {
        let once = write(&blank(true), &story()).expect("written");
        assert_eq!(write(&once, &story()).expect("again"), once);
        assert_eq!(write(&blank(true), &StorySoFar::default()).unwrap(), blank(true));
    }

    /// An event appended rewrites the events' list alone, after the file's last byte; the level-ups' slot and every
    /// byte before the end are left as they were.
    #[test]
    fn an_event_appended_rewrites_the_events_alone() {
        let once = write(&blank(true), &story()).expect("written");
        let mut more = story();
        more.events.push(StoryEvent {
            id: 274_844,
            play_time: 19,
            logged_at: 1_796_412_580,
            screenshot: String::new(),
        });
        let twice = write(&once, &more).expect("written");
        assert_eq!(read(&twice), more);
        let (events, level_ups) = slots(&twice);
        assert_eq!(level_ups, slots(&once).1, "the level-ups' list stands");
        let data = File::parse(&once).unwrap().data_offset();
        assert!(
            events as usize >= once.len() - data,
            "the new list is after the old file's end"
        );
        let (old_events, _) = slots(&once);
        let unchanged = |b: &[u8]| {
            let mut b = b[..once.len()].to_vec();
            let file = File::parse(&once).unwrap();
            let at = file.root().unwrap().child(l::STORY_SO_FAR).unwrap().offset();
            b[at..at + 4].copy_from_slice(&old_events.to_le_bytes());
            b
        };
        assert_eq!(
            unchanged(&twice),
            once,
            "nothing but the events' slot changed in the old bytes"
        );
    }

    /// What the engine's own saves hold: an empty number list and an empty list of structs are null; a string's count
    /// includes its NUL, so "" is one unit; a fresh struct's bytes no field covers are 0xFF.
    #[test]
    fn empty_lists_are_null_and_strings_keep_their_nul() {
        let written = write(&blank(true), &story()).expect("written");
        let file = File::parse(&written).unwrap();
        let top = file.root().unwrap();
        let held = top.child(l::STORY_SO_FAR).unwrap();
        let event = held.structs(l::SSF_EVENT_LIST)[0];
        let word = |at: usize| u32::from_le_bytes(written[at..at + 4].try_into().unwrap());
        let screenshot = event.field(l::SSF_SCREENSHOT).unwrap().offset as usize;
        let text = file.data_offset() + word(event.offset() + screenshot) as usize;
        assert_eq!(
            (word(text), &written[text + 4..text + 6]),
            (1, &[0u8, 0][..]),
            "one unit, the NUL"
        );
        assert_eq!(
            &written[event.offset() + 20..event.offset() + 24],
            &[FILL; 4],
            "the padding"
        );
        let level_up = held.structs(l::SSF_LEVEL_UP_LIST)[0];
        assert!(!level_up.has_list(l::SSF_SPELL_LIST), "no spells: a null list");
        let dagger = level_up.structs(l::SSF_EQUIPMENT_LIST)[0];
        assert!(!dagger.has_list(l::SSF_ITEM_DATA), "no properties: a null list");
        let resref = dagger.field(l::SSF_EQUIPMENT_RESREF).unwrap().offset as usize;
        let text = file.data_offset() + word(dagger.offset() + resref) as usize;
        assert_eq!(word(text) as usize, "gen_im_wep_mel_dag_dag".len() + 1);
    }

    /// `GetStorySoFarStruct` (0x006431B0) finding no struct, the recorders write nothing: a save with none comes back
    /// as it was, whatever the story.
    #[test]
    fn a_save_with_no_story_struct_is_left_as_it_is() {
        let bare = blank(false);
        assert_eq!(read(&bare), StorySoFar::default());
        assert_eq!(write(&bare, &story()).expect("left"), bare);
    }
}
