//! `GUI::GUIPaperdoll`: the character's data, the portrait, the seeded characters and the head morph.

use crate::game_modes::chargen::Picks;
use crate::game_modes::chargen::gui_char_gen_base::Select;
use crate::game_modes::chargen::gui_char_gen_base::SelectKind;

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
pub fn set_portrait_background(world: &mut crate::world::World, value: f32) -> bool {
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
    /// seven portrait floats; the preset the Preset slider stands on ([`preset_name`]).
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
            .world
            .get(id)
            .filter(|c| c.kind == crate::world::state::object::ObjectType::Creature)?;
        Some((id, c.appearance))
    }) else {
        return true;
    };
    // The row is a word in the appearance (+0x58), compared as one (`CMP CX,DX` after 0x006C1469).
    let changed = row as u16 != COMMIT_EMPTIED_APPEARANCE;
    crate::game::items::equipment::set_appearance(f, hero, changed); // CALL 0x006C1400 at 0x008032AB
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_modes::chargen::cc_player::create_hero_from_chargen;
    use crate::game_modes::chargen::cc_player::reset_for_char_gen;
    use crate::game_modes::chargen::tests_support::STATE_ACTIVE;
    use crate::game_modes::chargen::tests_support::load_seeded;
    use crate::game_modes::chargen::tests_support::saved;
    use crate::game_modes::chargen::tests_support::seeded_file;
    use crate::game_modes::chargen::tests_support::world_with_hero;
    use crate::game_modes::chargen::tests_support::written_hero;
    use crate::math::Vec3;

    /// 0x007BC74C: with a creature on the paperdoll (+0x5C, past the test at 0x007BC6FF) the handler calls
    /// `CCCreature::UpdatePortrait`, which renders its portrait.
    #[test]
    fn an_update_portrait_renders_the_paper_creatures_portrait_again() {
        let mut due = true;
        assert!(handle_message_update_portrait_message(&mut due, true));
    }

    /// 0x007BC6FF: with no creature the handler jumps to its end, and the message is gone: a creature that comes later
    /// is not rendered for it.
    #[test]
    fn an_update_portrait_without_a_paper_creature_renders_nothing_and_is_spent() {
        let mut due = true;
        assert!(!handle_message_update_portrait_message(&mut due, false));
        assert!(!due, "the message is spent");
        assert!(
            !handle_message_update_portrait_message(&mut due, true),
            "the creature come later is not rendered for the old message"
        );
    }

    /// `UpdatePortrait` (0x006AE2D0) renders on every call (`Render(1, 1, 1)` at 0x006AE347, no test of a change): one
    /// render a message, a second message a second render, and none without a message.
    #[test]
    fn each_update_portrait_renders_once_and_none_renders_without_one() {
        let mut due = false;
        assert!(
            !handle_message_update_portrait_message(&mut due, true),
            "no message, no render"
        );
        for _ in 0..2 {
            due = true;
            assert!(handle_message_update_portrait_message(&mut due, true));
            assert!(!due);
            assert!(
                !handle_message_update_portrait_message(&mut due, true),
                "one render a message"
            );
        }
    }

    // CommandApplyMorph::Execute 0x007C14AC: in the head's camera mode the remade figure's weapons are hidden
    // (SetModelParts3And4Flag(false) at 0x007C14B5).
    #[test]
    fn a_figure_made_again_in_the_head_mode_has_its_weapons_hidden() {
        assert!(command_apply_morph_execute(HEAD_CAMERA_MODE));
    }

    // 0x007C14AF: any other mode skips the call, the whole body's (0) and a value past the head's alike.
    #[test]
    fn a_figure_made_again_in_another_mode_keeps_its_weapons_shown() {
        assert!(!command_apply_morph_execute(0));
        assert!(!command_apply_morph_execute(2));
        assert!(!command_apply_morph_execute(-1));
    }

    // 0x007C14AC: `CMP EAX,0x1`.
    #[test]
    fn the_head_camera_mode_is_1() {
        assert_eq!(HEAD_CAMERA_MODE, 1);
        assert!(command_apply_morph_execute(1));
    }

    // 0x007C1492: the paper creature's model has its voice-at-listener byte set.
    #[test]
    fn the_paper_creatures_voice_is_at_the_listener() {
        assert!(paper_creature_voice_at_listener(Some(7), Some(7)));
    }

    // The byte is set on the paper creature's model alone: another speaker, a voice with no speaker, and any voice while no
    // figure is made (the command has not run) are not at the listener.
    #[test]
    fn no_other_voice_is_at_the_listener() {
        assert!(!paper_creature_voice_at_listener(Some(8), Some(7)));
        assert!(!paper_creature_voice_at_listener(None, Some(7)));
        assert!(!paper_creature_voice_at_listener(Some(7), None));
        assert!(!paper_creature_voice_at_listener(None, None));
    }

    // Execute's byte as PlayVoice (0x00A5DBD7) and SetPosition (0x00A5CD85) read it: the paper creature's voice is put at
    // the listener and stays there; another's is above its speaker and follows it.
    #[test]
    fn the_paper_creatures_voice_is_put_at_the_listener_and_stays_there() {
        let paper = paper_creature_voice_at_listener(Some(7), Some(7));
        assert_eq!(
            crate::audio::voice_play::play_voice_emitter(Vec3::new(1.0, 2.0, 3.0), paper, Vec3::new(4.0, 5.0, 6.0)),
            Vec3::new(4.0, 5.0, 6.0)
        );
        assert!(!crate::audio::voice_play::voice_follows_model(paper));
        let other = paper_creature_voice_at_listener(Some(8), Some(7));
        assert_eq!(
            crate::audio::voice_play::play_voice_emitter(Vec3::new(1.0, 2.0, 3.0), other, Vec3::new(4.0, 5.0, 6.0)),
            Vec3::new(1.0, 2.0, 3.0 + crate::audio::voice_play::VOICE_EMITTER_HEIGHT)
        );
        assert!(crate::audio::voice_play::voice_follows_model(other));
    }

    /// Whether the hero was given its appearance again (LOD class 1, 0x006C1551) and whether as a changed one (its stuck
    /// projectiles removed, 0x006C15AA; its default sound set taken up again, 0x006BE021).
    fn reset_and_changed(world: &crate::world::World, hero: u32) -> (bool, bool) {
        let h = world.get(hero).unwrap();
        let reset = h.lod_class == crate::rendering::model_lod_level::LOD_CLASS_LEFT;
        let unstuck = world.unstuck.contains(&hero);
        let default_again = crate::world::creature::set_sound_set::sound_set(world, hero) == "ss_default";
        assert_eq!(unstuck, default_again, "the change's two marks go together");
        (reset, unstuck)
    }

    /// 0x0080304C: no paper creature, nothing at all: the head is not even asked for.
    #[test]
    fn commit_head_morph_does_nothing_without_a_paper_creature() {
        let (mut world, hero) = world_with_hero(5);
        let mut saved = vec![9, 9];
        let mut asked = false;
        let committed = commit_head_morph(
            &mut crate::scripting::commands::Functions::new(&mut world),
            false,
            || {
                asked = true;
                Some(vec![1, 2, 3])
            },
            Some(&mut saved),
            Some(hero),
        );
        assert!(!committed);
        assert!(!asked, "the queued commands are not run");
        assert_eq!(saved, [9, 9]);
        assert_eq!(reset_and_changed(&world, hero), (false, false));
    }

    /// 0x00803060 to 0x0080314A: the queued commands run before the head is taken, so the head saved is the one they made.
    #[test]
    fn commit_head_morph_takes_the_head_after_the_queued_commands() {
        let (mut world, _) = world_with_hero(5);
        let mut made: Option<Vec<u8>> = None;
        let mut saved = Vec::new();
        let committed = commit_head_morph(
            &mut crate::scripting::commands::Functions::new(&mut world),
            true,
            || {
                // The queued command makes the head; only then is it read.
                made = Some(vec![4, 5]);
                made.clone()
            },
            Some(&mut saved),
            None,
        );
        assert!(committed);
        assert_eq!(saved, [4, 5]);
    }

    /// 0x0080315A: a paper model with no head morph ends it: nothing saved, the hero left alone.
    #[test]
    fn commit_head_morph_does_nothing_more_without_a_head() {
        let (mut world, hero) = world_with_hero(5);
        let mut saved = vec![9, 9];
        let committed = commit_head_morph(
            &mut crate::scripting::commands::Functions::new(&mut world),
            true,
            || None,
            Some(&mut saved),
            Some(hero),
        );
        assert!(!committed);
        assert_eq!(saved, [9, 9]);
        assert_eq!(reset_and_changed(&world, hero), (false, false));
    }

    /// 0x008031DC to 0x00803229: the save's morph field is resized to the file and filled with it, over a longer or a
    /// shorter one.
    #[test]
    fn commit_head_morph_writes_the_file_over_the_saves_morph() {
        for before in [vec![], vec![9], vec![9, 9, 9, 9, 9]] {
            let (mut world, _) = world_with_hero(5);
            let mut saved = before;
            let committed = commit_head_morph(
                &mut crate::scripting::commands::Functions::new(&mut world),
                true,
                || Some(vec![1, 2, 3]),
                Some(&mut saved),
                None,
            );
            assert!(committed);
            assert_eq!(saved, [1, 2, 3]);
        }
    }

    /// 0x008031DA, 0x008031F3: a save with no hero record or morph field is not written, and the hero is still given its
    /// appearance again (both jumps land on 0x0080322B).
    #[test]
    fn commit_head_morph_sets_the_appearance_again_without_a_save_field() {
        let (mut world, hero) = world_with_hero(5);
        let committed = commit_head_morph(
            &mut crate::scripting::commands::Functions::new(&mut world),
            true,
            || Some(vec![1, 2, 3]),
            None,
            Some(hero),
        );
        assert!(committed);
        assert_eq!(reset_and_changed(&world, hero), (true, true));
    }

    /// 0x0080322E: a paperdoll with no hero still saves the head, and touches no creature.
    #[test]
    fn commit_head_morph_saves_the_head_without_a_hero() {
        let (mut world, hero) = world_with_hero(5);
        let mut saved = Vec::new();
        let committed = commit_head_morph(
            &mut crate::scripting::commands::Functions::new(&mut world),
            true,
            || Some(vec![1, 2, 3]),
            Some(&mut saved),
            None,
        );
        assert!(committed);
        assert_eq!(saved, [1, 2, 3]);
        assert_eq!(reset_and_changed(&world, hero), (false, false));
    }

    /// 0x0080329B, 0x008032AB, 0x006C1469: the hero's own appearance sized to row 0 and the copy set on it is a changed
    /// appearance for a hero at another row: LOD class 1, the stuck projectiles gone, the default sound set again; the
    /// row is what it was (0x006BDFFF).
    #[test]
    fn commit_head_morph_sets_a_changed_appearance_on_the_hero() {
        let (mut world, hero) = world_with_hero(5);
        let mut saved = Vec::new();
        let committed = commit_head_morph(
            &mut crate::scripting::commands::Functions::new(&mut world),
            true,
            || Some(vec![1]),
            Some(&mut saved),
            Some(hero),
        );
        assert!(committed);
        assert_eq!(reset_and_changed(&world, hero), (true, true));
        assert_eq!(world.get(hero).unwrap().appearance, 5);
    }

    /// 0x006C1469: a hero at the row its appearance is sized to, [`COMMIT_EMPTIED_APPEARANCE`], is set the same row and
    /// gender: built again (LOD class 1) with no change, so its projectiles and its sound set stay.
    #[test]
    fn commit_head_morph_sets_an_unchanged_appearance_on_a_hero_at_row_0() {
        let (mut world, hero) = world_with_hero(i32::from(COMMIT_EMPTIED_APPEARANCE));
        let committed = commit_head_morph(
            &mut crate::scripting::commands::Functions::new(&mut world),
            true,
            || Some(vec![1]),
            None,
            Some(hero),
        );
        assert!(committed);
        assert_eq!(reset_and_changed(&world, hero), (true, false));
        assert_eq!(
            crate::world::creature::set_sound_set::sound_set(&world, hero),
            "ss_other"
        );
    }

    /// A character written and read back is the same character, with the reader's quirks: a portrait float equal to an
    /// earlier one is dropped and the rest shift down (0x007BA7F0), so a seeded character whose seven values repeat has no
    /// portrait to put on the screen; abilities are listed once; and the reader asks for no field 0x3D0FD, where the writer
    /// put the preset name, so the record keeps the constructor's empty one.
    #[test]
    fn a_written_character_reads_back_but_for_repeated_floats() {
        let picks = {
            let mut p = Picks::default();
            p.assign_attribute(3, 2);
            p.assign_ability(100011);
            p
        };
        let hero = Hero {
            gender: 1,
            race: 3,
            class: 2,
            background: 4,
            name: "Tester".into(),
        };
        let portrait = PortraitRecord {
            pitch: 0.1,
            yaw: 0.2,
            distance: 0.3,
            move_h: 0.4,
            move_v: 0.5,
            background: 0.6,
            expression: 0.7,
        };
        let written = CharData::for_writing(Some(hero.clone()), true, &picks, &portrait, "HM_CPS_P01.mop").unwrap();
        let read = CharData::from_read(CharFields {
            gender: written.gender,
            race: written.race,
            class: written.class,
            background: written.background,
            name: written.name.clone(),
            attributes: written
                .attribute_ids
                .iter()
                .copied()
                .zip(written.attribute_points.iter().copied())
                .collect(),
            abilities: written.abilities.clone(),
            portrait: written.portrait.clone(),
            filename: written.filename.clone(),
        });
        assert_eq!(written.preset, "HM_CPS_P01.mop");
        assert_eq!(read.preset, "");
        assert_eq!(
            read,
            CharData {
                preset: String::new(),
                ..written.clone()
            }
        );
        assert_eq!(read.seeded_portrait(), Some(portrait));
        let flat = CharData::from_read(CharFields {
            portrait: vec![0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.5],
            abilities: vec![5, 5, 6],
            ..CharFields::default()
        });
        assert_eq!(flat.portrait, [0.0, 1.0, 0.5], "repeats dropped, the rest shifted down");
        assert_eq!(flat.seeded_portrait(), None, "too few left to hold a portrait");
        assert_eq!(flat.abilities, [5, 6]);
    }

    /// Nothing is written for a screen without its hero, appearance or head recipe (0x007BE490's guard): a half-made
    /// character never becomes a file.
    #[test]
    fn no_file_without_a_hero_and_a_head() {
        let hero = Hero {
            gender: 2,
            race: 2,
            class: 1,
            background: 1,
            name: "A".into(),
        };
        let (picks, portrait) = (Picks::default(), PortraitRecord::default());
        assert!(CharData::for_writing(None, true, &picks, &portrait, "").is_none());
        assert!(CharData::for_writing(Some(hero.clone()), false, &picks, &portrait, "").is_none());
        assert!(CharData::for_writing(Some(hero), true, &picks, &portrait, "").is_some());
    }

    /// The written record's single values are the hero's own: the appearance's gender byte, the stats' race, class and
    /// background, and the creature's name (0x007BF466 to 0x007BF5A4), and it has no file name of its own.
    #[test]
    fn the_written_record_carries_the_heros_values() {
        let written = CharData::for_writing(
            Some(written_hero()),
            true,
            &Picks::default(),
            &PortraitRecord::default(),
            "",
        )
        .unwrap();
        assert_eq!(written.gender, 2);
        assert_eq!(written.race, 3);
        assert_eq!(written.class, 1);
        assert_eq!(written.background, 4);
        assert_eq!(written.name, "Tester");
    }

    /// The portrait is written as seven floats: look up/down, turn, distance, move left/right, move up/down, background,
    /// expression (the getters at 0x007BF81B to 0x007BFA43). Equal values are all written: only the reader drops them.
    #[test]
    fn the_written_portrait_is_seven_floats_in_the_files_order() {
        let portrait = PortraitRecord {
            pitch: 1.0,
            yaw: 2.0,
            distance: 3.0,
            move_h: 4.0,
            move_v: 5.0,
            background: 6.0,
            expression: 7.0,
        };
        let written = CharData::for_writing(Some(written_hero()), true, &Picks::default(), &portrait, "").unwrap();
        assert_eq!(written.portrait, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        let flat = CharData::for_writing(
            Some(written_hero()),
            true,
            &Picks::default(),
            &PortraitRecord::default(),
            "",
        )
        .unwrap();
        assert_eq!(flat.portrait, [0.0; 7]);
    }

    /// `GetPortraitBackground` (0x007FE9A0): the record's +0x6C float as it is held (0x007FE9B7), with no rounding,
    /// clamping or default, so the character file's background is the record's own, fractions and signs kept.
    #[test]
    fn the_portrait_background_is_read_back_as_held() {
        for held in [2.75, -3.5, 0.0, 1000.25] {
            let portrait = PortraitRecord {
                background: held,
                ..PortraitRecord::default()
            };
            assert_eq!(portrait.to_list()[5], held);
            let written = CharData::for_writing(Some(written_hero()), true, &Picks::default(), &portrait, "").unwrap();
            assert_eq!(written.portrait[5], held);
        }
    }

    /// 0x007FE9A0: only +0x6C is read. The other fields never come back as the background, and the background never
    /// lands in their places.
    #[test]
    fn the_portrait_background_is_its_own_field_alone() {
        let others = PortraitRecord {
            pitch: 1.0,
            yaw: 2.0,
            distance: 3.0,
            move_h: 4.0,
            move_v: 5.0,
            background: 0.0,
            expression: 7.0,
        };
        assert_eq!(others.to_list()[5], 0.0);
        let alone = PortraitRecord {
            background: 6.0,
            ..PortraitRecord::default()
        };
        assert_eq!(alone.to_list(), [0.0, 0.0, 0.0, 0.0, 0.0, 6.0, 0.0]);
    }

    /// A character file `LoadHeadFromCharFile` takes: headed `GFF V4.0` and one byte longer than the header.
    fn char_file() -> Vec<u8> {
        let mut data = [CHAR_FILE_MAGIC, CHAR_FILE_VERSION].concat();
        data.resize(CHAR_FILE_HEADER_SIZE + 1, 0);
        data
    }

    fn head_list() -> Vec<String> {
        ["A", "B", "C"].map(String::from).to_vec()
    }

    /// `LoadHeadFromCharFile` (0x007B4210): with no paper creature (0x007B425A) nothing is done, whatever the file.
    #[test]
    fn no_paper_creature_leaves_the_head_untouched() {
        let file = char_file();
        let heads = head_list();
        assert_eq!(
            load_head_from_char_file(false, Some(&file), "B", &heads),
            CharFileHead::Untouched
        );
        assert_eq!(
            load_head_from_char_file(false, None, "B", &heads),
            CharFileHead::Untouched
        );
    }

    /// 0x007B4210: with a paper creature the editor is reset first (0x007B4292), so a file not found (0x007B42BD) or with
    /// no data (0x007B42DD) leaves the head reset and nothing more.
    #[test]
    fn a_missing_or_empty_char_file_only_resets_the_head() {
        let heads = head_list();
        assert_eq!(load_head_from_char_file(true, None, "B", &heads), CharFileHead::Reset);
        assert_eq!(
            load_head_from_char_file(true, Some(&[]), "B", &heads),
            CharFileHead::Reset
        );
    }

    /// 0x007B4210: a file loads only when longer than 0x1C bytes (0x007B42E6: exactly 0x1C is refused) and headed `GFF `
    /// (0x007B42EC) then `V4.0` (0x007B42F8); any other is only a reset.
    #[test]
    fn only_a_gff_v4_char_file_longer_than_its_header_loads() {
        assert_eq!(CHAR_FILE_HEADER_SIZE, 0x1C);
        assert_eq!(&CHAR_FILE_MAGIC, b"GFF ");
        assert_eq!(&CHAR_FILE_VERSION, b"V4.0");
        let heads = head_list();
        let good = char_file();
        assert!(matches!(
            load_head_from_char_file(true, Some(&good), "B", &heads),
            CharFileHead::Loaded { .. }
        ));
        assert_eq!(
            load_head_from_char_file(true, Some(&good[..CHAR_FILE_HEADER_SIZE]), "B", &heads),
            CharFileHead::Reset
        );
        let mut magic = good.clone();
        magic[3] = b'2';
        assert_eq!(
            load_head_from_char_file(true, Some(&magic), "B", &heads),
            CharFileHead::Reset
        );
        let mut version = good.clone();
        version[4..8].copy_from_slice(b"V3.2");
        assert_eq!(
            load_head_from_char_file(true, Some(&version), "B", &heads),
            CharFileHead::Reset
        );
    }

    /// 0x007B4210: the Preset slider goes to the first entry of the race and gender's list equal to the file's preset name
    /// (the loop leaves at 0x007B43CB), so a name listed twice gives its first place; the match is exact, case and all.
    #[test]
    fn the_char_files_preset_puts_the_slider_at_its_first_place() {
        let file = char_file();
        assert_eq!(
            load_head_from_char_file(true, Some(&file), "C", &head_list()),
            CharFileHead::Loaded { preset_at: Some(2) }
        );
        let twice: Vec<String> = ["A", "B", "B"].map(String::from).to_vec();
        assert_eq!(
            load_head_from_char_file(true, Some(&file), "B", &twice),
            CharFileHead::Loaded { preset_at: Some(1) }
        );
        assert_eq!(
            load_head_from_char_file(true, Some(&file), "b", &twice),
            CharFileHead::Loaded { preset_at: None }
        );
    }

    /// 0x007B4210: a preset name not in the list leaves the slider where it was (0x007B43DE skips the store at
    /// 0x007B43F2), an empty list included (0x007B438A).
    #[test]
    fn an_unlisted_char_file_preset_leaves_the_slider() {
        let file = char_file();
        assert_eq!(
            load_head_from_char_file(true, Some(&file), "Z", &head_list()),
            CharFileHead::Loaded { preset_at: None }
        );
        assert_eq!(
            load_head_from_char_file(true, Some(&file), "A", &[]),
            CharFileHead::Loaded { preset_at: None }
        );
    }

    /// 0x007B4210: a valid file's head is loaded whether or not its preset name is listed (0x007B432E, then 0x007B43FA to
    /// 0x007B440A follow either way), a file with no preset name ("") included.
    #[test]
    fn a_valid_char_file_loads_its_head_listed_or_not() {
        let file = char_file();
        for name in ["B", "Z", ""] {
            assert!(
                matches!(
                    load_head_from_char_file(true, Some(&file), name, &head_list()),
                    CharFileHead::Loaded { .. }
                ),
                "preset {name:?}"
            );
        }
    }

    /// A paper creature's portrait with every field distinct, so a field written to the wrong place shows.
    fn distinct_portrait() -> PortraitRecord {
        PortraitRecord {
            pitch: 1.5,
            yaw: -2.25,
            distance: 3.75,
            move_h: -0.5,
            move_v: 0.125,
            background: 6.0,
            expression: 7.0,
        }
    }

    /// SavePortraitSettingsToPlayerChar (0x007FECF0): each of the seven goes to its own save field, pitch +0x58
    /// (0x007FED5A), yaw +0x5C (0x007FED92), distance +0x60 (0x007FEDCA), left/right +0x64 (0x007FEE02), up/down +0x68
    /// (0x007FEE3A), background +0x6C (0x007FEE81), expression +0x7C (0x007FEEB9).
    #[test]
    fn save_portrait_settings_0x007fed5a_writes_each_field_to_its_own() {
        let mine = distinct_portrait();
        let mut saved = PortraitRecord::default();
        assert!(mine.save_portrait_settings_to_player_char(Some(&mut saved)));
        assert_eq!(saved.pitch, 1.5);
        assert_eq!(saved.yaw, -2.25);
        assert_eq!(saved.distance, 3.75);
        assert_eq!(saved.move_h, -0.5);
        assert_eq!(saved.move_v, 0.125);
        assert_eq!(saved.background, 6.0);
        assert_eq!(saved.expression, 7.0);
    }

    /// SavePortraitSettingsToPlayerChar (0x007FECF0): the values go as the paper creature holds them, no clamp, scale or
    /// sign change (the record's address pushed straight to SetFloat; the background's plain read, FSTP at 0x007FEE6F),
    /// so the save's portrait reads back as the paper creature's, out-of-range values too.
    #[test]
    fn save_portrait_settings_0x007fee6f_writes_values_as_held() {
        let mine = PortraitRecord {
            pitch: -400.0,
            yaw: 1000.0,
            distance: -3.0,
            move_h: 250.0,
            move_v: -250.0,
            background: -1.0,
            expression: 99.5,
        };
        let mut saved = PortraitRecord::default();
        assert!(mine.save_portrait_settings_to_player_char(Some(&mut saved)));
        assert_eq!(saved, mine);
        assert_eq!(saved.to_list(), mine.to_list());
    }

    /// SavePortraitSettingsToPlayerChar (0x007FECF0): with no hero record in the save (`GetPlayerCharCharStruct`
    /// 0x00643420 gives a null handle, JZ at 0x007FED21) nothing is written.
    #[test]
    fn save_portrait_settings_0x007fed21_without_a_record_writes_nothing() {
        assert!(!distinct_portrait().save_portrait_settings_to_player_char(None));
    }

    /// SavePortraitSettingsToPlayerChar (0x007FECF0): a save without the portrait fields (HasField false at 0x007FED37
    /// and each after) gets none added: the hero's saved portrait stays absent.
    #[test]
    fn save_portrait_settings_0x007fed37_adds_no_missing_fields() {
        let mut saved: Option<PortraitRecord> = None;
        assert!(!distinct_portrait().save_portrait_settings_to_player_char(saved.as_mut()));
        assert_eq!(saved, None);
    }

    /// SavePortraitSettingsToPlayerChar (0x007FECF0): a portrait the save already held is replaced whole, every one of
    /// the seven SetFloat calls made (0x007FED5A to 0x007FEEB9), nothing of the old kept, zeros included.
    #[test]
    fn save_portrait_settings_0x007feeb9_overwrites_the_old_portrait_whole() {
        let old = distinct_portrait();
        let mine = PortraitRecord::default();
        let mut saved = old;
        assert!(mine.save_portrait_settings_to_player_char(Some(&mut saved)));
        assert_eq!(saved, mine);
        assert_ne!(saved, old);
    }

    /// SetPortraitBackground (0x007FF450): the value given goes, as it is, into the party hero's own record (+0x6C; the
    /// argument read again at 0x007FF4C3, set at 0x007FF4D5), which held none of the setter's before.
    #[test]
    fn set_portrait_background_0x007ff4d5_writes_the_heros_record_as_given() {
        for value in [1.0, 4.0, 20.0, 2.5] {
            let mut world = crate::world::World::default();
            let hero = world.create_hero();
            assert_eq!(world.get(hero).unwrap().creature.portrait_background, None);
            assert!(set_portrait_background(&mut world, value));
            assert_eq!(world.get(hero).unwrap().creature.portrait_background, Some(value));
        }
    }

    /// SetPortraitBackground (0x007FF450): with no party (0x007FF486) or no hero creature (0x007FF4A8) nothing but the paper
    /// creature's record is written, and the call completes.
    #[test]
    fn set_portrait_background_0x007ff4a8_without_a_hero_writes_no_creature() {
        let mut world = crate::world::World::default();
        let other = world.add(
            crate::world::state::object::ObjectType::Creature,
            "other",
            "other",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        // A world is made with its hero: the hero deleted leaves the party's hero id naming no creature.
        let hero = world.hero();
        world.destroy(hero);
        assert!(world.get(world.hero()).is_none());
        assert!(!set_portrait_background(&mut world, 6.0));
        assert_eq!(world.get(other).unwrap().creature.portrait_background, None);
    }

    /// SetPortraitBackground (0x007FF450): the one creature written is the party's hero (`GetHero` 0x007FF495 to
    /// `GetCreatureById` 0x007FF4A1); another creature keeps the backdrop it had.
    #[test]
    fn set_portrait_background_0x007ff495_writes_the_hero_alone() {
        let mut world = crate::world::World::default();
        let hero = world.create_hero();
        let other = world.add(
            crate::world::state::object::ObjectType::Creature,
            "other",
            "other",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        assert!(set_portrait_background(&mut world, 8.0));
        assert_eq!(world.get(hero).unwrap().creature.portrait_background, Some(8.0));
        assert_eq!(world.get(other).unwrap().creature.portrait_background, None);
    }

    /// SetPortraitBackground (0x007FF450) compares nothing before its Set (0x007FF4D5): each call writes, the same value
    /// again or another, and the last one given is the one held.
    #[test]
    fn set_portrait_background_0x007ff4d5_writes_at_every_call() {
        let mut world = crate::world::World::default();
        let hero = world.create_hero();
        assert!(set_portrait_background(&mut world, 3.0));
        assert!(set_portrait_background(&mut world, 3.0));
        assert_eq!(world.get(hero).unwrap().creature.portrait_background, Some(3.0));
        assert!(set_portrait_background(&mut world, 11.0));
        assert_eq!(world.get(hero).unwrap().creature.portrait_background, Some(11.0));
        assert!(set_portrait_background(&mut world, 1.0));
        assert_eq!(world.get(hero).unwrap().creature.portrait_background, Some(1.0));
    }

    /// `CharData::CharData` (0x007B7A60): a new record's gender is 0, the byte attribute at +0x58 built from a zero byte
    /// (0x007B7ABF, 0x007B7AC3).
    #[test]
    fn a_new_char_data_has_gender_zero() {
        assert_eq!(CharData::default().gender, 0);
    }

    /// 0x007B7A60: a new record's race, class and background are 0, the int attributes at +0x68, +0x78 and +0x88 each
    /// built from 0 (0x007B7AD0 to 0x007B7AF9).
    #[test]
    fn a_new_char_data_has_no_race_class_or_background() {
        let d = CharData::default();
        assert_eq!((d.race, d.class, d.background), (0, 0, 0));
    }

    /// 0x007B7A60: a new record's name is empty, the string attribute at +0x98 built from an empty string (0x007B7B07 to
    /// 0x007B7B18), and so is its file name, the one at +0x130 (0x007B7BCF to 0x007B7BE4).
    #[test]
    fn a_new_char_data_has_no_name_or_file() {
        let d = CharData::default();
        assert!(d.name.is_empty());
        assert!(d.filename.is_empty());
        assert_eq!(d.get(&["Name"]).as_deref(), Some(""));
        assert_eq!(d.get(&["Filename"]).as_deref(), Some(""));
    }

    /// 0x007B7A60: a new record's attribute ids (+0xC0), attribute points (+0xDC), abilities (+0xF8) and portrait floats
    /// (+0x114) are empty arrays (0x007B7B2B to 0x007B7BBC), so it holds no portrait record.
    #[test]
    fn a_new_char_data_has_empty_lists() {
        let d = CharData::default();
        assert!(d.attribute_ids.is_empty());
        assert!(d.attribute_points.is_empty());
        assert!(d.abilities.is_empty());
        assert!(d.portrait.is_empty());
        assert_eq!(d.seeded_portrait(), None);
    }

    /// 0x007B7A60 with `ReadCharFile` (0x007BA7F0): a record read from a file that holds nothing is the record the
    /// constructor makes.
    #[test]
    fn a_char_data_read_from_nothing_is_a_new_one() {
        assert_eq!(CharData::from_read(CharFields::default()), CharData::default());
    }

    /// 0x007B7A60: the single members are read by the names given them: `Gender` (0x007B7C35), `Race` (0x007B7C9B),
    /// `Class` (0x007B7CFC), `Background` (0x007B7D60), `Name` (0x007B7DC4) and `Filename` (0x007B7F52).
    #[test]
    fn char_data_single_members_are_read_by_their_names() {
        let d = CharData {
            gender: 2,
            race: 1,
            class: 3,
            background: 5,
            name: "Tester".into(),
            filename: "seed.chr".into(),
            ..CharData::default()
        };
        assert_eq!(d.get(&["Gender"]).as_deref(), Some("2"));
        assert_eq!(d.get(&["Race"]).as_deref(), Some("1"));
        assert_eq!(d.get(&["Class"]).as_deref(), Some("3"));
        assert_eq!(d.get(&["Background"]).as_deref(), Some("5"));
        assert_eq!(d.get(&["Name"]).as_deref(), Some("Tester"));
        assert_eq!(d.get(&["Filename"]).as_deref(), Some("seed.chr"));
        let new = CharData::default();
        for member in ["Gender", "Race", "Class", "Background"] {
            assert_eq!(new.get(&[member]).as_deref(), Some("0"), "{member}");
        }
    }

    /// 0x007B7A60: the lists are read by name and index: `AttributeIDs` (0x007B7E28), `AttributePoints` (0x007B7E8C) and
    /// `Abilities` (0x007B7EF0). Each has a size, and an index past its end reads nothing.
    #[test]
    fn char_data_lists_are_read_by_name_and_index() {
        let d = CharData {
            attribute_ids: vec![1, 4],
            attribute_points: vec![2, -1],
            abilities: vec![7, 8, 9],
            ..CharData::default()
        };
        assert_eq!(d.get(&["AttributeIDs", "0"]).as_deref(), Some("1"));
        assert_eq!(d.get(&["AttributeIDs", "1"]).as_deref(), Some("4"));
        assert_eq!(d.get(&["AttributePoints", "1"]).as_deref(), Some("-1"));
        assert_eq!(d.get(&["Abilities", "2"]).as_deref(), Some("9"));
        assert_eq!(d.get(&["Abilities", "3"]), None);
        assert_eq!(d.get(&["AttributeIDs", "2"]), None);
        assert_eq!(d.count("AttributeIDs"), Some(2));
        assert_eq!(d.count("AttributePoints"), Some(2));
        assert_eq!(d.count("Abilities"), Some(3));
        let new = CharData::default();
        for list in ["AttributeIDs", "AttributePoints", "Abilities"] {
            assert_eq!(new.count(list), Some(0), "{list}");
            assert_eq!(new.get(&[list, "0"]), None, "{list}");
        }
    }

    /// 0x007B7A60: the portrait floats (+0x114) are built (0x007B7BBC) but given no name, so no name reads them, and no
    /// name but the nine given reads anything.
    #[test]
    fn the_portrait_floats_have_no_member_name() {
        let d = CharData {
            portrait: vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7],
            preset: "HM_CPS_P01.mop".into(),
            ..CharData::default()
        };
        for name in ["Portrait", "PortraitFloats", "Preset", "gender", ""] {
            assert_eq!(d.get(&[name]), None, "{name}");
            assert_eq!(d.get(&[name, "0"]), None, "{name}");
            assert_eq!(d.count(name), None, "{name}");
        }
        assert_eq!(d.count("Gender"), None);
    }

    /// `ReadCharFile` (0x007BA7F0): the gender byte, race, class, background and name are set as read, unchanged
    /// (slot +0x54 at 0x007BA914, 0x007BA94D, 0x007BA986, 0x007BA9C5, 0x007BAA0A).
    #[test]
    fn read_char_file_0x007ba7f0_takes_the_single_fields_as_read() {
        let read = CharData::from_read(CharFields {
            gender: 2,
            race: 7,
            class: 9,
            background: 11,
            name: "Ana Maria".into(),
            ..CharFields::default()
        });
        assert_eq!(
            (read.gender, read.race, read.class, read.background, read.name.as_str()),
            (2, 7, 9, 11, "Ana Maria")
        );
    }

    /// `ReadCharFile` (0x007BA7F0): each attribute struct pushes its id and its points side by side in the file's order,
    /// with no IndexOf before the pushes (0x007BAB69, 0x007BABA0), so a repeated id and repeated points are both kept.
    #[test]
    fn read_char_file_0x007ba7f0_pushes_every_attribute_pair_repeats_too() {
        let read = CharData::from_read(CharFields {
            attributes: vec![(3, 2), (1, 2), (3, 5)],
            ..CharFields::default()
        });
        assert_eq!(read.attribute_ids, [3, 1, 3]);
        assert_eq!(read.attribute_points, [2, 2, 5]);
    }

    /// `ReadCharFile` (0x007BA7F0): a portrait float equal to one already held is dropped (IndexOf at 0x007BAD76, push at
    /// 0x007BAD87), and those after it shift down; a value first seen late is still kept.
    #[test]
    fn read_char_file_0x007ba7f0_drops_a_repeated_portrait_float() {
        let read = CharData::from_read(CharFields {
            portrait: vec![0.5, 0.25, 0.5, 1.0, 0.25, 2.0, 0.5],
            ..CharFields::default()
        });
        assert_eq!(read.portrait, [0.5, 0.25, 1.0, 2.0]);
    }

    /// `ReadCharFile` (0x007BA7F0) asks for no field 0x3D0FD: the record read has the empty preset its constructor made,
    /// whatever the file holds there (the field is `LoadHeadFromCharFile`'s, 0x007B4210).
    #[test]
    fn read_char_file_0x007ba7f0_reads_no_preset() {
        let read = CharData::from_read(CharFields {
            name: "A".into(),
            filename: "a.chr".into(),
            ..CharFields::default()
        });
        assert_eq!(read.preset, CharData::default().preset);
        assert!(read.preset.is_empty());
    }

    /// `ReadCharFile` (0x007BA7F0): a file with none of the three lists (the list reader null, 0x007BAA4F, 0x007BAC2F,
    /// 0x007BAD0B) leaves each list of the fresh record empty, as made.
    #[test]
    fn read_char_file_0x007ba7f0_a_file_without_lists_leaves_them_empty() {
        let read = CharData::from_read(CharFields {
            gender: 1,
            ..CharFields::default()
        });
        assert!(read.attribute_ids.is_empty() && read.attribute_points.is_empty());
        assert!(read.abilities.is_empty() && read.portrait.is_empty());
        assert_eq!(read.count("Abilities"), Some(0));
    }

    /// 0x007B7A60 with `ReadCharFile` (0x007BA7F0): the reader puts the name the file was read by in the `Filename` the
    /// constructor made empty (0x007BADD0); the record the writer makes has none.
    #[test]
    fn the_read_file_name_is_kept_as_filename() {
        let read = CharData::from_read(CharFields {
            filename: "a.chr".into(),
            ..CharFields::default()
        });
        assert_eq!(read.filename, "a.chr");
        assert_eq!(read.get(&["Filename"]).as_deref(), Some("a.chr"));
        let hero = Hero {
            gender: 1,
            race: 3,
            class: 1,
            background: 2,
            name: "A".into(),
        };
        let written =
            CharData::for_writing(Some(hero), true, &Picks::default(), &PortraitRecord::default(), "").unwrap();
        assert!(written.filename.is_empty());
    }

    /// Creation's reset (`ResetForCharGen` 0x0069E120) leaves a game with only a fresh hero: the old hero (0x0069E141 not
    /// taken), the pool's followers and what they own (`DestroyParty` 0x0069DDA0: a pool id with no creature, the hero
    /// already deleted, is passed over, 0x0069DE55; each follower's own areas of effect deleted before it, 0x0069DE70,
    /// 0x0069DEA5 and 0x0069DEB6 not taken, every member walked, 0x0069DECF; the party object deleted, 0x0069DEEB not
    /// taken), the party's money and plots go; the new hero, made with no game loading (`LoadFromSavegame(NULL)`,
    /// 0x0069DBD9 taken; made and the party's, 0x0069DD3D and 0x0069DD41 not taken), has its template laid over it, is
    /// the one the world calls the hero, and its ENTER is queued to the module (`RaiseEntryEvents`).
    #[test]
    fn a_reset_for_creation_leaves_only_a_fresh_hero() {
        let mut w = crate::world::World::default();
        w.tick(30.0);
        let old = w.hero();
        let follower = w.add(
            crate::world::state::object::ObjectType::Creature,
            "alistair",
            "gen00fl_alistair",
            1,
            Vec3::ZERO,
        );
        crate::game::party::membership::restore_follower_state(&mut w, follower, 1);
        let aoe = w.add(
            crate::world::state::object::ObjectType::AreaOfEffect,
            "aura",
            "",
            1,
            Vec3::ZERO,
        );
        w.get_mut(aoe).unwrap().aoe.as_mut().unwrap().owner = follower;
        let party = w.party();
        w.get_mut(party).unwrap().state.insert("money", 250);
        w.plots.load(&[("plot".to_owned(), [1, 0, 0, 0])]);
        w.map_zoom = 0.5;
        w.legend_visible = true;
        let mut laid_on = None;
        let hero = reset_for_char_gen(&mut w, |_, h| {
            laid_on = Some(h);
            true
        });
        assert_eq!(laid_on, Some(hero), "the template is laid over the new hero");
        assert_eq!(w.hero(), hero);
        assert_ne!(hero, old, "a new creature, not the old one kept");
        for gone in [old, follower, aoe, party] {
            assert!(w.get(gone).is_none(), "{gone} is deleted");
        }
        assert!(w.is_hero(hero), "CharType 1 (0x0069DA05)");
        assert_eq!(w.money(hero), 0, "a new party's purse");
        assert!(w.plots.write_to_save().is_empty(), "a new party's plot manager");
        assert_eq!(
            (w.map_zoom, w.legend_visible),
            (1.0, false),
            "a new party's map settings (0x0069D200)"
        );
        assert_eq!(crate::game::party::membership::members(&w), [hero]);
        assert_eq!(w.play_time() as i32, 0, "ResetPlayTime");
        assert!(w.has_queued(8), "ENTER to the module");
    }

    /// With no hero to delete (0x0069E141 taken) the reset still makes the party and the hero afresh.
    #[test]
    fn a_reset_with_no_hero_still_makes_one() {
        let mut w = crate::world::World::default();
        let old = w.hero();
        w.destroy(old);
        let hero = reset_for_char_gen(&mut w, |_, _| true);
        assert!(w.get(hero).is_some_and(|_| w.is_hero(hero)));
    }

    /// `CCPlayer::CreateParty` (0x0069D200), through `ResetForCharGen` (0x0069E120): a new party object is the player's
    /// (+0x58, 0x0069D25F), the replaced one gone.
    #[test]
    fn create_party_0x0069d200_makes_a_new_party_the_players() {
        let mut w = crate::world::World::default();
        let old = w.party();
        reset_for_char_gen(&mut w, |_, _| true);
        let party = w.party();
        assert_ne!(party, old);
        assert!(
            w.get(party)
                .is_some_and(|p| p.kind == crate::world::state::object::ObjectType::Party)
        );
        assert!(w.get(old).is_none());
    }

    /// `CCPlayer::CreateParty` (0x0069D200): the new party is as its constructor (0x0063A3C0) leaves it, an empty purse and
    /// no recipes.
    #[test]
    fn create_party_0x0069d200_starts_the_party_empty() {
        let mut w = crate::world::World::default();
        let party = w.party();
        w.get_mut(party).unwrap().state.insert("money", 40);
        w.recipes.push(9);
        reset_for_char_gen(&mut w, |_, _| true);
        assert_eq!(w.get(w.party()).unwrap().state.get("money").copied().unwrap_or(0), 0);
        assert!(w.recipes.is_empty());
    }

    /// `CCParty::GetHero` (0x0062F390) answers the id the party holds as its hero (+0x1F8), as it is: an id whose object is
    /// gone is still answered.
    #[test]
    fn get_hero_0x0062f390_answers_the_held_id_even_with_no_object() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        assert!(w.get(hero).is_some());
        w.destroy(hero);
        assert_eq!(w.hero(), hero);
    }

    /// `CreateHeroFromChargen` (0x0069DF10): the old hero deleted (0x0069DF9A), the party replaced (`DestroyParty`
    /// 0x0069DDA0, `CreateParty` 0x0069D200) and a new hero made (0x0069DFB8), which is the party's hero.
    #[test]
    fn create_hero_from_chargen_0x0069df9a_replaces_hero_and_party() {
        let mut w = crate::world::World::default();
        let (old, party) = (w.hero(), w.party());
        let mut made = crate::scripting::value::OBJECT_INVALID;
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            false,
            |_, h| {
                made = h;
                true
            },
            |_| {}
        ));
        assert!(w.get(old).is_none());
        assert!(w.get(party).is_none());
        assert_ne!(w.party(), party);
        assert_ne!(made, old);
        assert_eq!(w.hero(), made);
        assert!(w.get(made).is_some());
    }

    /// `ResetForCharGen` (0x0069E120): `DestroyParty` (0x0069E14F) deletes the pool's followers and the party object.
    #[test]
    fn reset_for_char_gen_0x0069e14f_deletes_followers_and_party() {
        let mut w = crate::world::World::default();
        let follower = w.add(
            crate::world::state::object::ObjectType::Creature,
            "follower",
            "follower",
            1,
            Vec3::ZERO,
        );
        crate::game::party::membership::restore_follower_state(&mut w, follower, STATE_ACTIVE);
        let party = w.party();
        reset_for_char_gen(&mut w, |_, _| true);
        assert!(w.get(follower).is_none());
        assert!(w.get(party).is_none());
    }

    /// A record that leaves the hero out of the party (0x0069DFC8 not taken) has it joined as the player: ACTIVE
    /// (0x0069E015) with player_core its script (0x0069DFCE).
    #[test]
    fn a_hero_the_record_leaves_out_of_the_party_joins_it() {
        let mut w = crate::world::World::default();
        let made = create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |w, hero| {
                crate::game::party::membership::restore_follower_state(
                    w,
                    hero,
                    crate::game::party::membership::AVAILABLE,
                );
                w.get_mut(hero).unwrap().script = "other".into();
                true
            },
            |_| {},
        );
        assert!(made);
        let hero = w.hero();
        assert_eq!(crate::game::party::membership::members(&w), [hero]);
        assert_eq!(w.get(hero).unwrap().script, "player_core");
    }

    /// 0x007BB090: the list it had is emptied (DestroyAll at 0x007BB0E3) before the gate; with no creation screen or no
    /// paperdoll on it (0x007BB0FE, 0x007BB10A) the jump to 0x007BB366 skips FindFiles and ReadCharFile, and the list
    /// ends empty.
    #[test]
    fn seeded_list_is_emptied_whatever_the_gate() {
        let mut seeded = vec![CharData::default(), CharData::from_read(seeded_file("Old", 1))];
        load_seeded(&mut seeded, false, [Some(seeded_file("A", 1))]);
        assert!(seeded.is_empty());
    }

    /// 0x007BB090 with ReadCharFile (0x007BA7F0, at 0x007BB28E): each record is the file as read into a fresh record,
    /// repeats in the abilities and portrait dropped, the name read by kept as Filename.
    #[test]
    fn seeded_record_is_the_file_as_read() {
        let mut file = seeded_file("A", 1);
        file.abilities = vec![10, 11, 10];
        file.portrait = vec![0.5, 0.5, 1.0];
        let mut seeded = Vec::new();
        load_seeded(&mut seeded, true, [Some(file.clone())]);
        assert_eq!(seeded, vec![CharData::from_read(file)]);
        let r = &seeded[0];
        assert_eq!(r.abilities, [10, 11]);
        assert_eq!(r.portrait, [0.5, 1.0]);
        assert_eq!(r.attribute_ids, [1, 2]);
        assert_eq!(r.attribute_points, [4, 5]);
        assert_eq!(r.filename, "A.chr");
    }

    /// 0x007BB090: a file ReadCharFile cannot read (not found, no data, too short or not GFF V4.0: 0x007BA849, 0x007BA869
    /// to 0x007BA88B) still adds a record, the constructor's (0x007B7A60 at 0x007BB247), Filename empty too, in its place.
    #[test]
    fn unreadable_seeded_file_adds_the_made_record() {
        let mut seeded = Vec::new();
        load_seeded(
            &mut seeded,
            true,
            [Some(seeded_file("A", 1)), None, Some(seeded_file("C", 3))],
        );
        assert_eq!(seeded.len(), 3);
        assert_eq!(seeded[1], CharData::default());
        assert_eq!(seeded[1].filename, "");
        assert_eq!(seeded[2].name, "C");
    }

    /// 0x007BB090: with the gate open and no file listed (JBE at 0x007BB22F) the list ends empty.
    #[test]
    fn no_seeded_file_leaves_the_list_empty() {
        let mut seeded = vec![CharData::from_read(seeded_file("Old", 1))];
        load_seeded(&mut seeded, true, std::iter::empty());
        assert!(seeded.is_empty());
    }

    /// 0x007BB090: a second load replaces the first's records (DestroyAll each time), not adds to them.
    #[test]
    fn a_second_seeded_load_replaces_the_first() {
        let mut seeded = Vec::new();
        load_seeded(
            &mut seeded,
            true,
            [Some(seeded_file("A", 1)), Some(seeded_file("B", 2))],
        );
        load_seeded(&mut seeded, true, [Some(seeded_file("C", 3))]);
        assert_eq!(seeded, vec![CharData::from_read(seeded_file("C", 3))]);
    }

    /// 0x007BB090: with no creation screen or no paperdoll on it (JZ at 0x007BB0FE, 0x007BB10A) the jump to 0x007BB366
    /// passes the loop, so ReadCharFile (0x007BB28E) is never called.
    #[test]
    fn a_closed_gate_reads_no_seeded_file() {
        let mut seeded = Vec::new();
        let files = vec!["a.chr".to_string(), "b.chr".to_string()];
        let read = |_: &str| -> Option<CharFields> { panic!("ReadCharFile at 0x007BB28E is jumped over") };
        handle_message_load_seeded_characters(&mut seeded, false, &files, read);
        assert!(seeded.is_empty());
    }

    /// 0x007BB090: past the gate ReadCharFile (0x007BB28E) is called once per list entry, with the entry's name
    /// (0x007BB27A), in the list's order; a name listed twice is read and kept twice.
    #[test]
    fn each_seeded_file_is_read_once_by_its_name_in_order() {
        let mut seeded = Vec::new();
        let files = vec!["Z.chr".to_string(), "a.chr".to_string(), "Z.chr".to_string()];
        let mut asked = Vec::new();
        handle_message_load_seeded_characters(&mut seeded, true, &files, |name| {
            asked.push(name.to_string());
            Some(CharFields {
                filename: name.to_string(),
                ..CharFields::default()
            })
        });
        assert_eq!(asked, files);
        let kept: Vec<&str> = seeded.iter().map(|c| c.filename.as_str()).collect();
        assert_eq!(kept, ["Z.chr", "a.chr", "Z.chr"]);
    }

    /// 0x007BB090: the message is always handled (MOV AL,1 at 0x007BB370): gate closed, nothing listed, or a file
    /// ReadCharFile gets nothing from.
    #[test]
    fn a_seeded_load_is_always_handled() {
        let mut seeded = Vec::new();
        let none = |_: &str| -> Option<CharFields> { None };
        let files = vec!["a.chr".to_string()];
        assert!(handle_message_load_seeded_characters(&mut seeded, false, &files, none));
        assert!(handle_message_load_seeded_characters(&mut seeded, true, &[], none));
        assert!(handle_message_load_seeded_characters(&mut seeded, true, &files, none));
        assert_eq!(seeded, vec![CharData::default()]);
    }

    fn seven_floats(first: f32) -> Vec<f32> {
        (0..SEEDED_PORTRAIT_FLOATS).map(|i| first + i as f32).collect()
    }

    /// 0x007BB3A0: an index not below the list's length (unsigned, JNC at 0x007BB407) jumps to 0x007BB860, past
    /// ReadCharFile (0x007BB4CE), and the message is not handled.
    #[test]
    fn a_seeded_index_past_the_list_is_not_handled() {
        let seeded = vec![CharData::from_read(seeded_file("A", 1))];
        let read = |_: &str| -> Option<CharFields> { panic!("ReadCharFile at 0x007BB4CE is jumped over") };
        assert_eq!(
            handle_message_update_paper_doll_from_seeded_character(&seeded, 1, Some(7), read),
            None
        );
        assert_eq!(
            handle_message_update_paper_doll_from_seeded_character(&seeded, u32::MAX, Some(7), read),
            None
        );
        assert_eq!(
            handle_message_update_paper_doll_from_seeded_character(&[], 0, Some(7), read),
            None
        );
    }

    /// 0x007BB3A0: with no creation screen or no paperdoll on it (0x007BB43C, 0x007BB449) nothing is done and the
    /// message is not handled.
    #[test]
    fn no_screen_paperdoll_leaves_the_seeded_pick_unhandled() {
        let seeded = vec![CharData::from_read(seeded_file("A", 1))];
        let read = |_: &str| -> Option<CharFields> { panic!("ReadCharFile at 0x007BB4CE is jumped over") };
        assert_eq!(
            handle_message_update_paper_doll_from_seeded_character(&seeded, 0, None, read),
            None
        );
    }

    /// 0x007BB3A0: past the gate the message is handled (MOV AL,1 at 0x007BB85C) even when ReadCharFile (0x007BB4CE)
    /// leaves the fresh record as made and there is no portrait (the JC at 0x007BB657 skips the setters).
    #[test]
    fn a_seeded_pick_past_the_gate_is_handled_even_unread() {
        let seeded = vec![CharData::from_read(seeded_file("A", 1))];
        let update = handle_message_update_paper_doll_from_seeded_character(&seeded, 0, Some(7), |_| None);
        assert!(update.is_some());
        assert_eq!(update.unwrap().portrait, None);
    }

    /// 0x007BB3A0: each select names the screen's paperdoll's creature (+0x58), old 0, and only the background's asks
    /// for the update (0x007BB602).
    #[test]
    fn seeded_selects_name_the_paperdolls_creature() {
        let seeded = vec![CharData::from_read(seeded_file("A", 1))];
        let update = handle_message_update_paper_doll_from_seeded_character(&seeded, 0, Some(130), |_| {
            Some(seeded_file("A", 1))
        })
        .unwrap();
        assert!(update.selects.iter().all(|s| s.creature == 130 && s.old == 0));
        let updates: Vec<bool> = update.selects.iter().map(|s| s.update).collect();
        assert_eq!(updates, [false, false, false, true]);
    }

    /// 0x007BB3A0: a file that cannot be read again leaves the fresh record as made (0x007B7A60 at 0x007BB456): every
    /// select carries 0 and no portrait is set, whatever the listed record holds.
    #[test]
    fn an_unreadable_seeded_file_selects_zeros() {
        let mut file = seeded_file("A", 1);
        file.portrait = seven_floats(1.0);
        let seeded = vec![CharData::from_read(file)];
        let update = handle_message_update_paper_doll_from_seeded_character(&seeded, 0, Some(7), |_| None).unwrap();
        assert!(update.selects.iter().all(|s| s.new == 0));
        assert_eq!(update.portrait, None);
    }

    /// 0x007BB3A0: the head is loaded from the listed record's Filename (LoadHeadFromCharFile at 0x007BB630), not the
    /// fresh read's.
    #[test]
    fn the_seeded_head_comes_from_the_listed_file() {
        let seeded = vec![
            CharData::from_read(seeded_file("A", 1)),
            CharData::from_read(seeded_file("B", 2)),
        ];
        let update =
            handle_message_update_paper_doll_from_seeded_character(&seeded, 1, Some(7), |_| Some(seeded_file("Z", 3)))
                .unwrap();
        assert_eq!(update.head_file, "B.chr");
    }

    /// 0x007BB3A0: the portrait is set only where the fresh read holds at least seven floats (0x007BB654), and its
    /// values are the listed record's first seven in the setters' order (0x007BB663 on).
    #[test]
    fn the_seeded_portrait_is_gated_on_the_fresh_read_and_valued_from_the_list() {
        let mut listed = seeded_file("A", 1);
        listed.portrait = seven_floats(1.0);
        let seeded = vec![CharData::from_read(listed)];
        let mut fresh = seeded_file("A", 1);
        fresh.portrait = seven_floats(20.0);
        let update =
            handle_message_update_paper_doll_from_seeded_character(&seeded, 0, Some(7), |_| Some(fresh)).unwrap();
        assert_eq!(
            update.portrait,
            Some(PortraitRecord {
                pitch: 1.0,
                yaw: 2.0,
                distance: 3.0,
                move_h: 4.0,
                move_v: 5.0,
                background: 6.0,
                expression: 7.0,
            })
        );
        let mut short = seeded_file("A", 1);
        short.portrait = seven_floats(20.0)[..SEEDED_PORTRAIT_FLOATS - 1].to_vec();
        let update =
            handle_message_update_paper_doll_from_seeded_character(&seeded, 0, Some(7), |_| Some(short)).unwrap();
        assert_eq!(
            update.portrait, None,
            "six floats in the fresh read: no setter, no save"
        );
    }

    /// 0x007BB3A0 with ReadCharFile (0x007BA7F0): the fresh read drops repeated floats, so a file whose seven repeat
    /// brings no portrait even though it holds seven.
    #[test]
    fn repeated_portrait_floats_in_the_seeded_file_bring_no_portrait() {
        let mut file = seeded_file("A", 1);
        file.portrait = vec![1.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let seeded = vec![CharData::from_read(file.clone())];
        let update =
            handle_message_update_paper_doll_from_seeded_character(&seeded, 0, Some(7), |_| Some(file)).unwrap();
        assert_eq!(update.portrait, None);
    }
}
