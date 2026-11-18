//! `GUI::GUIPaperdoll`: the character's data, the portrait, the seeded characters and the head morph.

use crate::game_modes::chargen::Picks;
use crate::game_modes::chargen::gui_char_gen_base::Select;
use crate::game_modes::chargen::gui_char_gen_base::SelectKind;
use crate::world::World;

/// `GUI::GUIPaperdoll::HandleMessage_UpdatePortraitMessage` (0x007BC6C0): where the paperdoll has a creature (+0x5C, the
/// test at 0x007BC6FF), its model's head morph is lent to the creature's portrait renderer (creature +0x7B0, its handle at
/// +0x1E4, 0x007BC73E), `CCCreature::UpdatePortrait` (0x006AE2D0, at 0x007BC74C) renders the creature's portrait again,
/// changed or not (`PortraitRenderer::Render(1, 1, 1)`, no test before it), and the handle is emptied (0x007BC77C). With
/// no creature nothing is rendered and the message is spent all the same. `due` is the message come and not yet answered
/// (the app's studio answers it on its next pass, where the exe renders inside the handler): it is taken, and the answer
/// is whether the paper creature's portrait is to be rendered again.
///
/// Left: the handler's other gate, the paperdoll's byte +0xD9 (0x007BC6E6), is the constructor's 1 (0x007BFF0E) and is
/// cleared on one paperdoll alone, the one `UpdateCharGenScreenshot` makes for itself (0x007C032B); the message is the
/// creation screen's own paperdoll's here, never that one's, so the gate always passes. The morph lent and taken back is the exe's way to the model's head for a
/// renderer that draws from the creature: the app's portrait figure is made from the paperdoll's own look.
pub fn handle_message_update_portrait_message(due: &mut bool, has_creature: bool) -> bool {
    std::mem::take(due) && has_creature
}

/// The paper creature's portrait camera record (creature +0x598, DAOLib dev/CHARGEN.md, "SavePortraitSettingsToPlayerChar"
/// and "The .chr reader and writer"): the seven floats the paperdoll's setters hold, which both the character file and the
/// save's `SavegamePlayerPortrait*` fields carry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PortraitRecord {
    /// Look up or down: the record's +0x58 (save field 16332).
    pub pitch: f32,
    /// Turn left or right: +0x5C (16333).
    pub yaw: f32,
    /// The camera's distance: +0x60 (16336).
    pub distance: f32,
    /// Move left or right: +0x64 (16337).
    pub move_h: f32,
    /// Move up or down: +0x68 (16338).
    pub move_v: f32,
    /// The background: +0x6C (16334; the save's field is called the tint, `GetPortraitBackground` 0x007FE9A0 reads it).
    pub background: f32,
    /// The expression: +0x7C (16335).
    pub expression: f32,
}

impl PortraitRecord {
    /// The seven in the order the character file keeps them (`WriteCharFile` 0x007BE490: look up/down, turn, distance, move
    /// left/right, move up/down, background, expression; field 0x3D100).
    pub fn to_list(self) -> [f32; 7] {
        [
            self.pitch,
            self.yaw,
            self.distance,
            self.move_h,
            self.move_v,
            self.background,
            self.expression,
        ]
    }

    /// A record from the file's list, as `UpdatePaperDollFromSeededCharacter` (0x007BB3A0) takes it: only a list of more than
    /// six values holds one (the setters are not called otherwise).
    pub fn from_list(list: &[f32]) -> Option<Self> {
        let [pitch, yaw, distance, move_h, move_v, background, expression, ..] = *list else {
            return None;
        };
        Some(Self {
            pitch,
            yaw,
            distance,
            move_h,
            move_v,
            background,
            expression,
        })
    }

    /// `SavePortraitSettingsToPlayerChar` (0x007FECF0): the record written over the save's portrait fields, field by field
    /// where the save has them (`HasField` 0x004D9F90 before each `WriteFloatById`). A save with no portrait (a hero the
    /// save gives none) is left as it is; `saved` models the fields as all there or all missing, as daolib-sys's
    /// `SavedPortrait` does. The engine tests each field alone (`HasField`'s result at 0x007FED37 for pitch, then
    /// 0x007FED6F, 0x007FEDA7 and the rest); which of them a save's struct holds is the save's data (INFERRED: 0x007FED37, a save made
    /// by the game has all seven or none). True where it was written.
    pub fn save_portrait_settings_to_player_char(&self, saved: Option<&mut PortraitRecord>) -> bool {
        match saved {
            Some(saved) => {
                *saved = *self;
                true
            }
            None => false,
        }
    }
}

/// `GUI::GUIPaperdoll::SetPortraitBackground` (0x007FF450), the Background slider's setter, past its first store: the
/// value it has put in the paper creature's record (+0x6C, 0x007FF477; the host's, with the other portrait sliders') is
/// put in the party hero's own record too, as it is given (the same argument, `FLD [ESP+8]` after the `PUSH ESI`,
/// 0x007FF4C3 to 0x007FF4D5), so the hero's portrait shows the backdrop chosen. Unlike the six other portrait setters it
/// renders no portrait again (no `CCCreature::RenderPortrait` 0x0069ED50).
///
/// The hero is the party's (`CClientExoApp::GetParty` 0x005D57C0, `CCParty::GetHero` 0x0062F390) as a creature
/// (`GetCreatureById` 0x005D58C0): with no party (0x007FF486) or no such creature (0x007FF4A8) nothing more is written.
/// The party is the player's from the start, so the hero creature is the one gate here. True where the hero took it.
///
/// Left: the test of the hero's record (0x007FF4BA). `CCCreature::InitMembers` (0x006B4070) makes every creature its
/// record (`PortraitProperties::PortraitProperties` 0x006A9F10), so the game cannot reach a hero with none.
pub fn set_portrait_background(world: &mut World, value: f32) -> bool {
    let hero = world.hero();
    match world
        .get_mut(hero)
        .filter(|h| h.kind == crate::world::state::object::ObjectType::Creature)
    {
        Some(h) => {
            h.creature.portrait_background = Some(value);
            true
        }
        None => false,
    }
}

/// A character file's contents as the paperdoll keeps them (`CharData`, 0x007B7A60, 0x158 bytes): the same record is what
/// `ReadCharFile` fills and `WriteCharFile` makes. The head's recipe (the file's `Head_Morph` struct) is the writer's own
/// input and is not part of this.
///
/// Its constructor, `GUIPaperdoll::CharData::CharData` (0x007B7A60), is `CharData::default()`: every value 0 and every
/// list and string empty (the attributes made at 0x007B7AC3 to 0x007B7BE4). The constructor then gives nine members the
/// names the movie's data reads them by ([`CharData::get`], [`CharData::count`]): `Gender` (+0x58), `Race` (+0x68),
/// `Class` (+0x78), `Background` (+0x88), `Name` (+0x98), the lists `AttributeIDs` (+0xC0), `AttributePoints` (+0xDC) and
/// `Abilities` (+0xF8) by index, and `Filename` (+0x130), named in that order (0x007B7BF8 to 0x007B7F61). The portrait
/// floats (+0x114) are given no name, so no path reads them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharData {
    /// The hero's gender: the byte at +0x50 of its appearance record (the file's field 0x3D0F6).
    pub gender: u8,
    pub race: u32,
    pub class: u32,
    pub background: u32,
    pub name: String,
    /// The attributes' ids and their points, side by side (`AttributeIDs` +0xC0 and `AttributePoints` +0xDC).
    pub attribute_ids: Vec<u32>,
    pub attribute_points: Vec<i32>,
    pub abilities: Vec<u32>,
    /// The portrait floats as the file has them (the writer's seven); [`CharData::from_read`] drops repeats.
    pub portrait: Vec<f32>,
    /// The head preset's name (the file's field 0x3D0FD), which the Preset slider's value picks from the race and gender's
    /// list.
    pub preset: String,
    /// The character file's resource name (`Filename`, +0x130): empty when made (0x007B7BE4); `ReadCharFile` keeps the
    /// name it read by (0x007BADD0), and a seeded character's head is loaded from it (`LoadHeadFromCharFile`, called at
    /// 0x007BB630).
    pub filename: String,
}

impl CharData {
    /// A member by the names the constructor (0x007B7A60) gives (a list's entry as `<list>.<n>`); none for another path,
    /// the portrait floats' included.
    pub fn get(&self, rest: &[&str]) -> Option<String> {
        fn at<T: ToString>(list: &[T], n: &str) -> Option<String> {
            list.get(n.parse::<usize>().ok()?).map(T::to_string)
        }
        match rest {
            ["Gender"] => Some(self.gender.to_string()),
            ["Race"] => Some(self.race.to_string()),
            ["Class"] => Some(self.class.to_string()),
            ["Background"] => Some(self.background.to_string()),
            ["Name"] => Some(self.name.clone()),
            ["Filename"] => Some(self.filename.clone()),
            ["AttributeIDs", n] => at(&self.attribute_ids, n),
            ["AttributePoints", n] => at(&self.attribute_points, n),
            ["Abilities", n] => at(&self.abilities, n),
            _ => None,
        }
    }

    /// A list member's size: the three lists the constructor (0x007B7A60) names; none for another.
    pub fn count(&self, list: &str) -> Option<usize> {
        match list {
            "AttributeIDs" => Some(self.attribute_ids.len()),
            "AttributePoints" => Some(self.attribute_points.len()),
            "Abilities" => Some(self.abilities.len()),
            _ => None,
        }
    }
}

/// What `ReadCharFile` (0x007BA7F0) reads of a character file, its root's struct 0x3D0F5: the gender byte (0x3D0F6), the
/// race, class and background dwords (0x3D0F7 to 0x3D0F9), the name (0x3D0FC), the attribute structs (list 0x3D0FA,
/// each id 0x3D0FE and points 0x3D0FF), the ability dwords (list 0x3D0FB) and the portrait floats (list 0x3D100); a field
/// the file lacks reads as 0 or empty. Not the preset's name (0x3D0FD), which the reader does not ask for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharFields {
    pub gender: u8,
    pub race: u32,
    pub class: u32,
    pub background: u32,
    pub name: String,
    /// The file's `ABLT` structs: attribute id and points.
    pub attributes: Vec<(u32, i32)>,
    pub abilities: Vec<u32>,
    pub portrait: Vec<f32>,
    /// The name the file was read by, which the reader keeps as the record's `Filename` (0x007BADD0).
    pub filename: String,
}

/// The hero as the writer reads it (`WriteCharFile` 0x007BE490: the paper creature's appearance byte, its stats' race, class
/// and background, and its name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hero {
    pub gender: u8,
    pub race: u32,
    pub class: u32,
    pub background: u32,
    pub name: String,
}

impl CharData {
    /// `ReadCharFile` (0x007BA7F0): the single values as read; the attribute ids and points pushed side by side as the file
    /// lists them; the abilities and the portrait floats each only if not already in the list, so a repeated value is
    /// dropped and the rest shift down (the writer's seven portrait floats can hit this: dev/CHARGEN.md, "The .chr reader
    /// and writer"). `LoadSeededCharacters` (0x007BB090) makes its list of the seeded characters by reading each `*.chr` of
    /// the seeded folder through this, replacing the list it had. The preset's name (field 0x3D0FD) is not among the
    /// fields asked for, so the record keeps the empty one it was made with; the `Filename` is the name the file was read
    /// by (slot +0x54 on +0x130 at 0x007BADD0).
    ///
    /// Left to the callers and the host: a resource not found, or one that is not a `GFF V4.0` file longer than its
    /// 0x1C-byte header (0x007BA849, 0x007BA869 to 0x007BA88B), leaves the record as made, which the callers give as
    /// [`CharData::default`] where their `read` answers none; the resource's release (0x007BADE1) is the host's dropping
    /// of the bytes. Not ported: the skip of an attribute element whose struct is null (0x007BAAD8), which
    /// [`CharFields::attributes`] cannot hold, and each list's notice to its observers (slot +0x24 at 0x007BABEC,
    /// 0x007BABFD, 0x007BACD9, 0x007BADB5), which a `Vec` has none of.
    pub fn from_read(fields: CharFields) -> Self {
        let mut abilities = Vec::new();
        for a in fields.abilities {
            if !abilities.contains(&a) {
                abilities.push(a);
            }
        }
        let mut portrait: Vec<f32> = Vec::new();
        for f in fields.portrait {
            if !portrait.contains(&f) {
                portrait.push(f);
            }
        }
        Self {
            gender: fields.gender,
            race: fields.race,
            class: fields.class,
            background: fields.background,
            name: fields.name,
            attribute_ids: fields.attributes.iter().map(|(id, _)| *id).collect(),
            attribute_points: fields.attributes.iter().map(|(_, points)| *points).collect(),
            abilities,
            portrait,
            // The reader reads no preset name (no field 0x3D0FD among those it asks for): the record keeps the one its
            // constructor made empty. `LoadHeadFromCharFile` (0x007B4210) reads that field from the file itself.
            preset: String::new(),
            filename: fields.filename,
        }
    }

    /// `WriteCharFile` (0x007BE490), what it puts in the file: nothing unless the paper creature, its stats, its appearance
    /// and the head's recipe are all there (`has_head`); the hero's choices; the picks (attributes in the id's order); the
    /// seven portrait floats; the preset the Preset slider stands on ([`preset_name`](crate::game_modes::chargen::gui_char_gen::preset_name)).
    ///
    /// Not ported, the file itself: past the guard the exe first builds the head and queues it on the paper creature
    /// (`BuildAndApplyHeadMorph(1)` 0x00809D50 at 0x007BE518), then makes a GFF4 `CHAR` `V0.1` file (0x007BE51D) whose
    /// root holds the head's recipe (struct 0x3D0F4, from the paperdoll's +0x1E4), this record's values (struct 0x3D0F5)
    /// and the preset's name, builds its image for `PC  ` (`BuildImage` 0x00A2BF50 at 0x007BFC07) and writes it to the
    /// path with `fopen(path, "w")` (0x007BFC27; where that fails nothing is written), and last writes the hero's stats
    /// (`WriteHeroStatsXml` 0x007B8ED0 at 0x007BFC58). Paragon's head recipe is DAOLib's `HeadPreset`, which gives back
    /// only its models, and no GFF4 writer is ported, so no bytes are made here.
    pub fn for_writing(
        hero: Option<Hero>,
        has_head: bool,
        picks: &Picks,
        portrait: &PortraitRecord,
        preset: &str,
    ) -> Option<Self> {
        let hero = hero.filter(|_| has_head)?;
        Some(Self {
            gender: hero.gender,
            race: hero.race,
            class: hero.class,
            background: hero.background,
            name: hero.name,
            attribute_ids: picks.attributes().map(|(id, _)| id).collect(),
            attribute_points: picks.attributes().map(|(_, points)| points).collect(),
            abilities: picks.abilities().to_vec(),
            portrait: portrait.to_list().to_vec(),
            preset: preset.to_owned(),
            filename: String::new(),
        })
    }

    /// `UpdatePaperDollFromSeededCharacter` (0x007BB3A0): a seeded character picked in the list is put on the screen by
    /// raising the screen's own select messages, in this order and each with no old choice: gender, race, class, and
    /// background (the only one that asks for the paper creature to be rebuilt and the head's first preset loaded). Each
    /// names `creature`, the paperdoll's (its +0x58 attribute, read at 0x007BB4F8 on).
    pub fn seeded_selects(&self, creature: u32) -> [Select; 4] {
        let pick = |kind, new: i32, update| Select {
            kind,
            creature,
            old: 0,
            new,
            update,
        };
        [
            pick(SelectKind::Gender, i32::from(self.gender), false),
            pick(SelectKind::Race, self.race as i32, false),
            pick(SelectKind::Class, self.class as i32, false),
            pick(SelectKind::Background, self.background as i32, true),
        ]
    }

    /// The portrait a seeded character brings, put in the paperdoll's setters and written to the save (0x007BB3A0): only a
    /// file with more than six floats left after the reader's repeats were dropped has one.
    pub fn seeded_portrait(&self) -> Option<PortraitRecord> {
        PortraitRecord::from_list(&self.portrait)
    }
}

/// The files `LoadSeededCharacters` (0x007BB090) lists in the `SEEDEDCHARACTERS` folder: the pattern given `FindFiles`
/// (0x004C97C0) at 0x007BB1AF, the string at 0x00B21D14 (pushed at 0x007BB185).
pub const SEEDED_CHARACTERS_PATTERN: &str = "*.chr";

/// `GUI::GUIPaperdoll::HandleMessage_LoadSeededCharactersMessage` (0x007BB090): the paperdoll's `SeededCharacters` list
/// (its token at +0x100, the list at +0x10C) made again. The list it had is emptied first, whatever follows
/// (`DestroyAll` 0x0068F840 at 0x007BB0E3). Only where the creation screen (the GUI manager's screen 1, its slot 0x60 at
/// 0x007BB0FA) is up and has a paperdoll (its +0x110, 0x007BB104) is it filled again: `screen_paperdoll` says so, and
/// without it the jump to 0x007BB366 passes the listing and every read. Then `files` are the names `FindFiles`
/// (0x004C97C0) gives for [`SEEDED_CHARACTERS_PATTERN`] in the `SEEDEDCHARACTERS` folder alias, in the order it lists
/// them, and each is read once, in that order, by `ReadCharFile` (0x007BA7F0 at 0x007BB28E, the loop 0x007BB240 to
/// 0x007BB300) into a fresh record: `read` gives the file's fields by its name, or none where the resource is not found
/// or is not a `GFF V4.0` file longer than its header (0x007BA849, 0x007BA869 to 0x007BA88B), which leaves the record as
/// made ([`CharData::default`], the constructor 0x007B7A60 at 0x007BB247) and still adds it. Each record is added at the
/// end (`push_back` 0x006F1340 at 0x007BB2D6), one per file listed.
///
/// The message is always handled, gate or not (`MOV AL,1` at 0x007BB370): the result.
///
/// Left to the host: the folder is a resource source for the reading only (`AddSource` 0x004C7EA0 at 0x007BB217 before
/// the loop, `ReleaseSource` 0x004C80F0 at 0x007BB328 after it), and, gate or not, the token is told its list changed
/// (its slot 0x24, called on +0x100 at 0x007BB36E).
pub fn handle_message_load_seeded_characters(
    seeded: &mut Vec<CharData>,
    screen_paperdoll: bool,
    files: &[String],
    mut read: impl FnMut(&str) -> Option<CharFields>,
) -> bool {
    seeded.clear();
    if screen_paperdoll {
        seeded.extend(
            files
                .iter()
                .map(|name| read(name).map(CharData::from_read).unwrap_or_default()),
        );
    }
    true
}

/// The portrait floats a re-read seeded record needs for its portrait to be set (`CMP EAX,0x7` at 0x007BB654).
pub const SEEDED_PORTRAIT_FLOATS: usize = 7;

/// What `UpdatePaperDollFromSeededCharacter` (0x007BB3A0) has the screen and the paperdoll do, in this order, for the host
/// to carry out.
#[derive(Clone, Debug, PartialEq)]
pub struct SeededUpdate {
    /// The creation screen's own select handlers, called in turn (gender 0x00736760, race 0x00736860, class 0x007369F0,
    /// background 0x00736C80): [`CharData::seeded_selects`] of the record read again.
    pub selects: [Select; 4],
    /// The file the screen's paperdoll loads its head from (`LoadHeadFromCharFile` 0x007B4210 at 0x007BB630): the listed
    /// record's `Filename` (+0x130).
    pub head_file: String,
    /// Where there is one, the portrait put in the paperdoll's seven setters (0x007FF310 to 0x007FF4E0, 0x007BB68B to
    /// 0x007BB7BD) and then written to the save (`SavePortraitSettingsToPlayerChar` 0x007FECF0 at 0x007BB7C4).
    pub portrait: Option<PortraitRecord>,
}

/// `GUI::GUIPaperdoll::HandleMessage_UpdatePaperDollFromSeededCharacterMessage` (0x007BB3A0): the seeded character at
/// `index` (the message's +4) put on the screen. Not handled (none, `XOR AL,AL` at 0x007BB860) where the index is not
/// below the list's length (unsigned, `JNC` at 0x007BB407) or the creation screen (GUI manager screen 1, slot 0x60 cast to
/// `GUICharGen` at 0x007BB430) is not up or has no paperdoll (+0x110, 0x007BB449); `paperdoll` is that paperdoll's
/// creature (its +0x58 attribute, read at 0x007BB506 for each message) where there is one.
///
/// The listed record's file is read again into a fresh record (`ReadCharFile` 0x007BA7F0 at 0x007BB4CE, by the listed
/// `Filename`): `read` gives its fields, or none where it cannot be read, which leaves the record as made
/// ([`CharData::default`]). The selects are that fresh record's. The portrait is set only where the fresh record has
/// at least seven floats (`CMP EAX,0x7; JC` at 0x007BB654), and its values are the listed record's first seven
/// (`At(0..6)` on the listed record's +0x114, 0x007BB663 on).
///
/// Left to the host: the `SEEDEDCHARACTERS:` source is added before the read (0x007BB497) and released after the
/// portrait (0x007BB7EB). The message is handled (`MOV AL,1` at 0x007BB85C) once the gate is passed.
pub fn handle_message_update_paper_doll_from_seeded_character(
    seeded: &[CharData],
    index: u32,
    paperdoll: Option<u32>,
    read: impl FnOnce(&str) -> Option<CharFields>,
) -> Option<SeededUpdate> {
    let listed = seeded.get(usize::try_from(index).ok()?)?;
    let creature = paperdoll?;
    let fresh = read(&listed.filename).map(CharData::from_read).unwrap_or_default();
    let portrait = if fresh.portrait.len() >= SEEDED_PORTRAIT_FLOATS {
        PortraitRecord::from_list(&listed.portrait)
    } else {
        None
    };
    Some(SeededUpdate {
        selects: fresh.seeded_selects(creature),
        head_file: listed.filename.clone(),
        portrait,
    })
}

/// The Preset slider's place for a head preset's name (`LoadHeadFromCharFile` 0x007B4210): the first entry of the race and
/// gender's list that equals it, which the slider (paperdoll +0x298) is then set to. None leaves the slider where it was.
pub fn preset_index(heads: &[String], name: &str) -> Option<usize> {
    heads.iter().position(|h| h == name)
}

/// A character file's first four bytes, `GFF ` (the dword compared at 0x007B42EC).
pub const CHAR_FILE_MAGIC: [u8; 4] = 0x2046_4647u32.to_le_bytes();
/// A character file's next four bytes, its version `V4.0` (the dword compared at 0x007B42F8).
pub const CHAR_FILE_VERSION: [u8; 4] = 0x302E_3456u32.to_le_bytes();
/// The size a character file must be longer than (`CMP ESI,0x1C; JBE` at 0x007B42E3).
pub const CHAR_FILE_HEADER_SIZE: usize = 0x1C;

/// What `LoadHeadFromCharFile` (0x007B4210) does to the paperdoll's head editor, for the host to carry out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharFileHead {
    /// The paperdoll has no paper creature (its +0x5C attribute, 0x007B425A): nothing is done, the editor not even reset.
    Untouched,
    /// The editor is reset (`ResetMorphEditor` 0x00808040, 0x007B4292) and nothing follows: the file is not found
    /// (0x007B42BD), has no data (0x007B42DD), is no longer than the header (0x007B42E6) or is not headed `GFF V4.0`
    /// (0x007B42F2, 0x007B42FF). The Preset slider stays where it was and the head is not built again.
    Reset,
    /// The editor is reset, then in this order: the file's head recipe (its struct 0x3D0F4) is loaded as a preset's file
    /// is (`LoadHeadPresetFile(.., false)` 0x00809F50, 0x007B432E); the Preset slider (+0x298) is set to `preset_at`,
    /// where there is one (0x007B43F2; none leaves it where it was); the sliders are read back from the recipe
    /// (`ReadSlidersFromRecipe` 0x00805F20, 0x007B43FA); their own targets are taken out (`KeepNonSliderTargets`
    /// 0x0080AB30, 0x007B4401); the head is built and put on the paper creature at once, not queued
    /// (`BuildAndApplyHeadMorph(0)` 0x00809D50, 0x007B440A).
    Loaded { preset_at: Option<usize> },
}

/// `GUIPaperdoll::LoadHeadFromCharFile` (0x007B4210): a seeded character's head, from its character file, put on the
/// paper creature. `paper_creature` is whether the paperdoll has one (+0x5C), `file` the file's bytes as the resources
/// give them (`Resources::Find` 0x004D5BA0 with the name; none where it is not found), `preset` the file's preset name
/// (its field 0x3D0FD, "" where it has none: the default given at 0x007B433C) and `heads` the hero's race and gender's
/// head presets (`CharGenMorphConfig`'s list at `GetHeroRaceGenderIndex` + 1, 0x007B4377). The slider's place is the
/// first entry equal to the name ([`preset_index`]: the loop leaves at its first match, 0x007B43CB), and the head is
/// loaded from the file whether or not the name is listed.
///
/// Left to the host, as for `LoadHeadPreset` (0x0080AC50), which makes the same two calls: before the reset the paper
/// creature's model object (`GetModelObject` 0x006958D0) has its slot 0xCC called (0x007B428E), and after the build the
/// paperdoll's object at +0x2D0, where there is one, has its slot 1 called (0x007B441E). Neither object's class is
/// read, so what the two do is not known.
pub fn load_head_from_char_file(
    paper_creature: bool,
    file: Option<&[u8]>,
    preset: &str,
    heads: &[String],
) -> CharFileHead {
    if !paper_creature {
        return CharFileHead::Untouched;
    }
    let is_char_file = |data: &[u8]| {
        data.len() > CHAR_FILE_HEADER_SIZE && data[0..4] == CHAR_FILE_MAGIC && data[4..8] == CHAR_FILE_VERSION
    };
    if file.is_some_and(is_char_file) {
        CharFileHead::Loaded {
            preset_at: preset_index(heads, preset),
        }
    } else {
        CharFileHead::Reset
    }
}

/// The appearance row `CommitHeadMorph` (0x00803000) sizes the hero's own appearance to before it gives the hero its
/// appearance back (`PUSH EDI`, EDI 0, at 0x0080329A for `SizeFromAprBase` 0x00748A40, which stores it at +0x58): the
/// row `SetAppearance` then compares the copy's with.
pub const COMMIT_EMPTIED_APPEARANCE: u16 = 0;

/// `GUI::GUIPaperdoll::CommitHeadMorph` (0x00803000), which the creation screen runs as the appearance and voice page
/// is left (`CharGenSelectAppearanceAndSoundSet` 0x00736E10 at 0x00736EDA, after the script's event and the portrait's
/// save): the head on the paper creature written into the save, and the hero given its appearance again. True where
/// a head was committed.
/// - No paper creature (the paperdoll's +0x5C attribute, 0x0080304C): nothing, and `paper_head` is not asked.
/// - The paperdoll's queued commands are run and the queue emptied (0x00803060 to 0x00803116: each not yet started
///   has its slot +4 called, each its slot +8), so a head a slider asked for is made first; then the paper model's
///   head morph is taken (the model's slot +0xE4, 0x0080314A). `paper_head` is both: the host runs what it has queued
///   and answers the head as a morph file, named `Head_Morph` and written for the PC (`GraphicsStructures::Morph::Write`
///   0x0056FA20 with 0x20204350 at 0x008031AB), or none where the paper model has no head morph (0x0080315A), which
///   ends it: nothing is saved and the hero is left alone.
/// - `saved` is the save's morph field for the hero (SavegamePlayerMorph 16950, `PUSH 0x4236` at 0x008031DC, in the
///   record `GetPlayerCharCharStruct` 0x00643420 gives), none where the save has no such record or field (0x008031DA,
///   0x008031F3): it is resized to the file's length and filled with its bytes (0x004DD730, then 0x004782F0 for each).
/// - `hero` is the paperdoll's hero (+0x58), none skipping the rest (0x0080322E). A copy of its appearance is made
///   (`CopyFrom` 0x0074A610 from hero +0x7B0), its own is sized to row [`COMMIT_EMPTIED_APPEARANCE`], and the copy is
///   set on it unforced (`SetAppearance(copy, 0, 0, 0)` 0x006C1400 at 0x008032AB). So for a hero whose row is not that
///   one the appearance counts as changed (0x006C1469): the creature is filed under LOD class 1 (0x006C1551), the
///   modal abilities are checked as for a shapechange (0x006C1591), the projectiles stuck in it go (0x006C15AA), its
///   visual effects are stopped (0x006C15B9) and the model is built again with its change set (`BuildModel` 0x006BDC70 at 0x006C16B8, which puts the copy back as
///   the hero's own at 0x006BDFFF, so the row is what it was, and takes the sound set and the effects up again). A
///   hero at that row is built again with no change.
///
/// Left: in game mode 0xB the hero's model is first allowed to be built (hero +0x7B4 set at 0x0080324D), and
/// `SetAppearance` does nothing for a creature not allowed; the script world keeps no such byte, its creatures'
/// models may always be built (as for `SetAppearanceType`). And before the sizing the hero's `AnimBase` (its +0x70
/// slot +0x60 at 0x00803283, the object `BuildModel` places with `AnimBase::SetPosition` 0x00A5CD50 at 0x006BDD0F)
/// has its slot +0x98 called with no argument (0x0080328F): a call on the model the host holds, of which the script
/// world has nothing.
pub fn commit_head_morph(
    f: &mut crate::scripting::commands::Functions<'_>,
    paper_creature: bool,
    paper_head: impl FnOnce() -> Option<Vec<u8>>,
    saved: Option<&mut Vec<u8>>,
    hero: Option<u32>,
) -> bool {
    if !paper_creature {
        return false;
    }
    let Some(file) = paper_head() else {
        return false;
    };
    if let Some(saved) = saved {
        *saved = file;
    }
    let Some((hero, row)) = hero.and_then(|id| {
        let c = f
            .game
            .world
            .get(id)
            .filter(|c| c.kind == crate::world::state::object::ObjectType::Creature)?;
        Some((id, c.appearance))
    }) else {
        return true;
    };
    // The row is a word in the appearance (+0x58), compared as one (`CMP CX,DX` after 0x006C1469).
    let changed = row as u16 != COMMIT_EMPTIED_APPEARANCE;
    crate::game::items::equipment::set_appearance(&mut f.game, hero, changed); // CALL 0x006C1400 at 0x008032AB
    true
}

/// The paperdoll's camera mode (its +0x144 attribute, which `UpdateCamera` 0x007B38A0 sets to its preset) that is the head's:
/// the 1 `CommandApplyMorph::Execute` compares it with (`CMP EAX,0x1` at 0x007C14AC).
pub const HEAD_CAMERA_MODE: i32 = 1;

/// `GUI::GUIPaperdoll::CommandApplyMorph::Execute` (0x007C1390), the second of the two commands a moved appearance slider
/// queues (`QueueMorphUpdate` 0x00802BF0): the paper creature's figure made again with the head the first command built.
/// True where the figure's weapons are then hidden: the remade figure's models come shown, and only in the head's camera
/// mode ([`HEAD_CAMERA_MODE`], 0x007C14AC) are those wielded in appearance slots 3 and 4 hidden again
/// (`SetModelParts3And4Flag(false)` 0x007B2D80 at 0x007C14B5); in the whole body's they stay shown.
///
/// Its other steps, and where Paragon does each:
/// - the pending morph lent to the paper creature's appearance (+0x7B0's +0x1E4, 0x007C1400), the figure made again from
///   it (`RefreshPaperCreature` 0x007B8600 at 0x007C1419), the morph taken back (0x007C144A) and the pending one let go
///   (0x007C1499): the app's stage makes the figure anew from the hero's look, its head with it, whenever it changes;
/// - the paper creature's sound set, copied before the figure is made again (+0x96C, 0x007C13D7) and given back after, not
///   as its default (`ForScript_SetSoundSet(set, 0)` 0x006BD0E0 at 0x007C1471), since making the figure takes the default
///   up again: Paragon's figure is made apart from the creature, whose set nothing touches then;
/// - the model's voice-at-listener byte set (0x007C1492), the remade model's as the first one's was:
///   [`paper_creature_voice_at_listener`];
/// - in the paperdoll's mode 1 (+0x140, 0x007C14BD), the figure put at the paperdoll's place (+0x130, the model's slot
///   0x14) and orientation (+0x120, slot 0x1C), `RefreshPaperCreature` having left it at the origin (0x007B874E): the
///   stage's figure is made at its mark and turn.
///
/// The chargen screenshot rendered again where the command is the paperdoll's latest (its +8 against the paperdoll's
/// +0x2F4, 0x007C1512; `UpdateCharGenScreenshot` 0x007C0190 at 0x007C1517) is the app's too: it keeps no queue of
/// commands, so each figure made again is the latest, and its picture is taken again once the figure is drawn
/// ([`crate::gui::paperdoll::Paperdoll::update_char_gen_screenshot`], ui/paperdoll.rs).
pub fn command_apply_morph_execute(camera_mode: i32) -> bool {
    camera_mode == HEAD_CAMERA_MODE
}

/// Part of `GUI::GUIPaperdoll::CommandApplyMorph::Execute` (0x007C1390): the voice-at-listener byte of the paper creature's
/// model (+0x1A8 of the `AnimBase` its +0x70 slot 0x60 answers, as `CCObject::GetModelObject` 0x006958D0 reaches it), set to
/// 1 at 0x007C1492 once the figure is made again, as the command that first makes the paper creature sets it
/// (`CommandCreateCreature::Execute` 0x007C0BF0). So a voice is at the listener ([`crate::audio::voice_play::play_voice_emitter`]) where
/// its speaker is the paper creature; `paper_creature` is none where the paperdoll has no figure made, and no other model
/// has the byte.
pub fn paper_creature_voice_at_listener(speaker: Option<u32>, paper_creature: Option<u32>) -> bool {
    speaker.is_some() && speaker == paper_creature
}
