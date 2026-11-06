//! A character made as the character creation screen makes one (DAOLib dev/CHARGEN.md, lib-agent-2's reading of GUICharGen): each
//! choice an event run at once on the module, the module its creator and the hero object 0, in the screen's order: start,
//! gender, race, class, background, voice, attributes, abilities, name, end. sys_chargen (through sp_module and module_core)
//! applies each to the hero; its end sends the module MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for the origin's
//! area (World.area_transition) once the dispatcher delivers it. This is what the choices are and the events they make; the
//! app (`paragon`, scripting/chargen.rs) runs them on the script world.

/// A character made as the character creation screen makes one (DAOLib dev/CHARGEN.md, lib-agent-2's
/// reading of GUICharGen): each choice an event run at once on the module, the module its creator
/// and the hero object 0, in the screen's order: start, gender, race, class, background, voice,
/// attributes, abilities, name, end. sys_chargen (through sp_module and module_core) applies each
/// to the hero; its end sends the module MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for the
/// origin's area (World.area_transition) once the dispatcher delivers it.
pub struct Chargen {
    pub gender: i32,
    /// RACE_*: 1 dwarf, 2 elf, 3 human.
    pub race: i32,
    /// CLASS_*: 1 warrior, 2 wizard, 3 rogue.
    pub class: i32,
    /// BACKGROUND_*: 1 Dalish, 2 commoner, 3 city, 4 magi, 5 noble.
    pub background: i32,
    /// A playersoundsets resource; empty for none chosen.
    pub sound_set: String,
    /// Points spent per attribute (PROPERTY_*: 1 Str, 2 Dex, 3 Will, 4 Mag, 5 Int, 6 Con).
    pub attributes: Vec<(i32, i32)>,
    /// Abilities taken (talents, spells, skills).
    pub abilities: Vec<i32>,
    pub name: String,
    /// The movie's exit point, as its CharGenEnd gives it; none where no movie ended creation.
    pub exit: Option<i32>,
}

/// The creation screen's events, by the script event's number (EVENT_TYPE_CHARGEN_*).
pub const CHARGEN_START: i32 = 44;
pub const CHARGEN_RACE: i32 = 46;
pub const CHARGEN_CLASS: i32 = 47;
pub const CHARGEN_VOICE: i32 = 48;
pub const CHARGEN_NAME: i32 = 49;
pub const CHARGEN_GENDER: i32 = 54;
pub const CHARGEN_BACKGROUND: i32 = 55;

pub const CHARGEN_SPECIALIZATION: i32 = 52;

/// A `CharGenSelect*` message's choice (the GUICharGen handlers, GOG 0x00736760 gender, 0x00736860 race, 0x007369F0 class,
/// 0x00736B80 specialization, 0x00736C80 background): the event it raises and the paper creature's rebuild kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectKind {
    Gender,
    Race,
    Class,
    Specialization,
    Background,
}

impl SelectKind {
    /// The message's name after `GUICharGen.`, as the movie sends it.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "CharGenSelectGender" => Self::Gender,
            "CharGenSelectRace" => Self::Race,
            "CharGenSelectClass" => Self::Class,
            "CharGenSelectSpecialization" => Self::Specialization,
            "CharGenSelectBackground" => Self::Background,
            _ => return None,
        })
    }

    /// The script event the choice raises.
    pub fn event(self) -> i32 {
        match self {
            Self::Gender => CHARGEN_GENDER,
            Self::Race => CHARGEN_RACE,
            Self::Class => CHARGEN_CLASS,
            Self::Specialization => CHARGEN_SPECIALIZATION,
            Self::Background => CHARGEN_BACKGROUND,
        }
    }

    /// `RebuildPaperCreature`'s kind argument (gender 0, race 1, class 2, background 3, specialization 4).
    pub fn paper_kind(self) -> i32 {
        match self {
            Self::Gender => 0,
            Self::Race => 1,
            Self::Class => 2,
            Self::Background => 3,
            Self::Specialization => 4,
        }
    }
}

/// A `CharGenSelect*` message as the movie sends it, `<creature> <old> <new> <update appearance>` (message +4, +8, +0xC,
/// +0x10; the specialization's is `<creature> <specialization> <update>`, its +8 and +0xC). A missing number is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Select {
    pub kind: SelectKind,
    pub old: i32,
    pub new: i32,
    /// Rebuild the paper creature and load the head's first preset after the events.
    pub update: bool,
}

impl Select {
    /// The message's arguments (the text after its name, split at spaces).
    pub fn parse(kind: SelectKind, tokens: &[&str]) -> Self {
        let n = |i: usize| tokens.get(i).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
        if kind == SelectKind::Specialization {
            Self {
                kind,
                old: 0,
                new: n(1),
                update: n(2) != 0,
            }
        } else {
            Self {
                kind,
                old: n(1),
                new: n(2),
                update: n(3) != 0,
            }
        }
    }

    /// The events the message raises, each as its ints, in order. The gender's is raised always, with the new value only
    /// (0x00736760); the specialization's when its value is nonzero, with it alone (0x00736B80); race, class and background
    /// raise one for the old choice (int 1 = 0, "unselected") if it is nonzero, then one for the new (int 1 = 1) if it is
    /// (0x00736860, 0x007369F0, 0x00736C80): the script undoes what the old choice gave before it applies the new.
    pub fn events(&self) -> Vec<Vec<i32>> {
        match self.kind {
            SelectKind::Gender => vec![vec![self.new]],
            SelectKind::Specialization => (self.new != 0).then(|| vec![self.new]).into_iter().collect(),
            _ => [(self.old, 0), (self.new, 1)]
                .into_iter()
                .filter(|(v, _)| *v != 0)
                .map(|(v, selected)| vec![v, selected])
                .collect(),
        }
    }
}

/// The screen's first events, in its order: the choices of gender, race, class and background.
pub const CHOICES: [i32; 5] = [
    CHARGEN_START,
    CHARGEN_GENDER,
    CHARGEN_RACE,
    CHARGEN_CLASS,
    CHARGEN_BACKGROUND,
];

impl Chargen {
    /// `CharGenEnd`'s int 1, the movie's exit point (DAOLib dev/CHARGEN.md, "CharGenEnd's int 1"): 1 BASIC, the Quick Play,
    /// where sys_chargen levels the character automatically (`AL_DoAutoLevelUp` spends the points left by its tables); 2
    /// ADVANCED, every page, where the player has spent them and nothing is levelled for him. A character with nothing
    /// spent by its maker is a Quick Play's.
    pub fn exit_point(&self) -> i32 {
        if let Some(exit) = self.exit {
            exit
        } else if self.attributes.is_empty() && self.abilities.is_empty() {
            1
        } else {
            2
        }
    }

    /// What a choice's event carries (its ints and strings) for a character's choices.
    pub fn choice(&self, kind: i32) -> (Vec<i32>, Vec<String>) {
        let ints = match kind {
            CHARGEN_START => vec![0],
            CHARGEN_GENDER => vec![self.gender],
            CHARGEN_RACE => vec![self.race, 1],
            CHARGEN_CLASS => vec![self.class, 1],
            CHARGEN_BACKGROUND => vec![self.background, 1],
            _ => vec![],
        };
        (ints, vec![])
    }

    /// The rest of a character's making, after its choices of gender, race, class and background: the voice, the
    /// attributes, the abilities and the name, each as (event number, ints, strings).
    pub fn finishing(&self) -> Vec<(i32, Vec<i32>, Vec<String>)> {
        let mut steps = Vec::new();
        if !self.sound_set.is_empty() {
            steps.push((CHARGEN_VOICE, vec![], vec![self.sound_set.clone()]));
        }
        steps.extend(
            self.attributes
                .iter()
                .map(|(a, p)| (crate::CHARGEN_ASSIGN_ATTRIBUTES, vec![*a, *p], vec![])),
        );
        // int 1 is 0 for a skill, talent or spell (sys_chargen spends properties 35 / 36), 1 only for a specialization.
        steps.extend(
            self.abilities
                .iter()
                .map(|a| (crate::CHARGEN_ASSIGN_ABILITIES, vec![*a, 0], vec![])),
        );
        let name = if self.name.is_empty() {
            "Hero".to_owned()
        } else {
            self.name.clone()
        };
        steps.push((CHARGEN_NAME, vec![], vec![name]));
        steps
    }
}

/// What the paperdoll keeps of the player's picks while the screen is up, for the character file it writes
/// (`GUIPaperdoll`'s `CharData`, 0x007B7A60: the attribute points at +0xDC, the abilities at +0xF0; DAOLib dev/CHARGEN.md).
/// The screen's own handlers (0x007FCD90, 0x007FCE60) raise the script events; the paperdoll listens to the same messages
/// and keeps this.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    /// Points spent per attribute id, in the id's order (a `std::map`): a refund to zero takes the entry out.
    attributes: std::collections::BTreeMap<u32, i32>,
    /// The abilities taken, each once, in the order they were taken.
    abilities: Vec<u32>,
}

impl Picks {
    /// `CharGenAssignAttribute <creature> <attribute> <points>` as the paperdoll takes it (`HandleMessage_CharGenAssignAttribute`
    /// 0x007B70C0): the points are added to the attribute's (negative for a refund) and an entry that comes to 0 is erased;
    /// an attribute not there yet is inserted with the points as given, even 0.
    pub fn assign_attribute(&mut self, attribute: u32, points: i32) {
        match self.attributes.get_mut(&attribute) {
            Some(total) => {
                *total += points;
                if *total == 0 {
                    self.attributes.remove(&attribute);
                }
            }
            None => {
                self.attributes.insert(attribute, points);
            }
        }
    }

    /// `CharGenAssignAbility <creature> <ability> <kind>` as the paperdoll takes it (0x007B8900): a negative id takes the
    /// ability back (its absolute value is removed), any other is added once. The kind (the message's +0xC) is not read.
    pub fn assign_ability(&mut self, ability: i32) {
        if ability < 0 {
            let taken = ability.unsigned_abs();
            self.abilities.retain(|a| *a != taken);
        } else if !self.abilities.contains(&ability.unsigned_abs()) {
            self.abilities.push(ability.unsigned_abs());
        }
    }

    /// The attributes' ids and points, in the id's order: the file's `AttributeIDs` and `AttributePoints`.
    pub fn attributes(&self) -> impl Iterator<Item = (u32, i32)> + '_ {
        self.attributes.iter().map(|(a, p)| (*a, *p))
    }

    /// The abilities taken, in order: the file's `Abilities`.
    pub fn abilities(&self) -> &[u32] {
        &self.abilities
    }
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
    /// `SavedPortrait` does (INFERRED: the engine tests each field alone, and a save made by the game has all seven or
    /// none). True where it was written.
    pub fn save_into(&self, saved: Option<&mut PortraitRecord>) -> bool {
        match saved {
            Some(saved) => {
                *saved = *self;
                true
            }
            None => false,
        }
    }
}

/// A character file's contents as the paperdoll keeps them (`CharData`, 0x007B7A60, 0x158 bytes): the same record is what
/// `ReadCharFile` fills and `WriteCharFile` makes. The head's recipe (the file's `Head_Morph` struct) is the writer's own
/// input and is not part of this.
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
}

/// What a character file holds, as the reader gets it from the format (`ReadCharFile`'s source).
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
    pub preset: String,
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
    /// the seeded folder through this, replacing the list it had.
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
            preset: fields.preset,
        }
    }

    /// `WriteCharFile` (0x007BE490), what it puts in the file: nothing unless the paper creature, its stats, its appearance
    /// and the head's recipe are all there (`has_head`); the hero's choices; the picks (attributes in the id's order); the
    /// seven portrait floats; the preset the Preset slider stands on ([`preset_name`]).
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
        })
    }

    /// `UpdatePaperDollFromSeededCharacter` (0x007BB3A0): a seeded character picked in the list is put on the screen by
    /// raising the screen's own select messages, in this order and each with no old choice: gender, race, class, and
    /// background (the only one that asks for the paper creature to be rebuilt and the head's first preset loaded).
    pub fn seeded_selects(&self) -> [Select; 4] {
        let pick = |kind, new: i32, update| Select {
            kind,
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

/// The Preset slider's place for a head preset's name (`LoadHeadFromCharFile` 0x007B4210): the first entry of the race and
/// gender's list that equals it, which the slider (paperdoll +0x298) is then set to. None leaves the slider where it was.
pub fn preset_index(heads: &[String], name: &str) -> Option<usize> {
    heads.iter().position(|h| h == name)
}

/// The name the Preset slider stands on, for the file (`WriteCharFile`): the list's entry at the slider's value rounded to
/// the nearest whole number (an even one on a tie, as the FPU's), and "" where the value is outside the list.
pub fn preset_name(heads: &[String], slider: f32) -> &str {
    let at = slider.round_ties_even();
    if at < 0.0 {
        return "";
    }
    heads.get(at as usize).map_or("", String::as_str)
}

/// Where `CharGenSaveInfo` (0x007371C0) writes the hero's character file: the character's folder under the PLAYERS alias,
/// the file named by the hero's name, or "Hero" where the hero is not found, plus ".chr". A name the file system cannot hold
/// as a file name gives none: the engine's `fopen` fails and nothing is written (the handler goes on without a word).
pub fn chr_path(players: &std::path::Path, folder: &str, hero_name: Option<&str>) -> Option<std::path::PathBuf> {
    let name = hero_name.unwrap_or("Hero");
    let invalid = |c: char| c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
    if name.contains(invalid) {
        return None;
    }
    Some(players.join(folder).join(format!("{name}.chr")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chargen(attributes: &[(i32, i32)], abilities: &[i32]) -> Chargen {
        Chargen {
            gender: 1,
            race: 3,
            class: 2,
            background: 4,
            sound_set: String::new(),
            attributes: attributes.to_vec(),
            abilities: abilities.to_vec(),
            name: "Tester".into(),
            exit: None,
        }
    }

    /// The Quick Play (nothing spent by the maker) ends the screen with exit point 1, where sys_chargen spends the points
    /// left by its tables; the pages' (every point spent by the player) with 2, where it spends none: a character made with
    /// his points spent must not have them spent again.
    #[test]
    fn creation_ends_with_the_movies_exit_point() {
        assert_eq!(chargen(&[], &[]).exit_point(), 1);
        assert_eq!(chargen(&[(4, 5)], &[]).exit_point(), 2);
        assert_eq!(chargen(&[], &[100011]).exit_point(), 2);
    }

    /// A finished character sends the rest of its choices in the screen's order, after gender, race, class and background: the
    /// voice, then each attribute, then each ability, and the name last (DAOLib dev/CHARGEN.md; sys_chargen applies each event as it
    /// comes, and the name ends the making). A voice is sent only if one was chosen, and an unnamed hero is "Hero".
    #[test]
    fn finishing_sends_the_choices_in_the_screens_order() {
        let mut maker = chargen(&[(1, 2), (4, 3)], &[100011, 100012]);
        maker.sound_set = "voice".into();
        let kinds: Vec<i32> = maker.finishing().iter().map(|s| s.0).collect();
        assert_eq!(
            kinds,
            [
                CHARGEN_VOICE,
                crate::CHARGEN_ASSIGN_ATTRIBUTES,
                crate::CHARGEN_ASSIGN_ATTRIBUTES,
                crate::CHARGEN_ASSIGN_ABILITIES,
                crate::CHARGEN_ASSIGN_ABILITIES,
                CHARGEN_NAME
            ]
        );
        let steps = maker.finishing();
        assert_eq!(steps[1].1, [1, 2]);
        assert_eq!(steps[3].1, [100011, 0], "int 1 is 0 for all but a specialization");
        assert_eq!(steps.last().unwrap().2, ["Tester"]);
        maker.sound_set.clear();
        maker.name.clear();
        let steps = maker.finishing();
        assert_ne!(steps[0].0, CHARGEN_VOICE);
        assert_eq!(steps.last().unwrap().2, ["Hero"]);
    }

    /// Changing a pick undoes the old one before it applies the new (0x00736860 and its class and background twins): the
    /// race's old value is raised as unselected, then the new as selected; a first pick (no old) raises only the new.
    #[test]
    fn a_changed_pick_unselects_the_old_choice_first() {
        let tokens = ["12", "3", "1", "1"];
        let s = Select::parse(SelectKind::Race, &tokens);
        assert_eq!(s.events(), vec![vec![3, 0], vec![1, 1]]);
        assert!(s.update);
        let first = Select::parse(SelectKind::Class, &["12", "0", "2", "0"]);
        assert_eq!(first.events(), vec![vec![2, 1]]);
        assert!(!first.update);
        assert_eq!(SelectKind::Class.event(), CHARGEN_CLASS);
    }

    /// What the player spent is what the file will say, and a point taken back leaves no trace: an attribute whose points
    /// come to nothing is dropped (0x007B70C0), an ability taken back is gone and one taken twice is there once
    /// (0x007B8900), and the file lists attributes by id whatever order they were spent in.
    #[test]
    fn picks_keep_what_the_player_still_has() {
        let mut picks = Picks::default();
        picks.assign_attribute(4, 2);
        picks.assign_attribute(1, 1);
        picks.assign_attribute(4, 1);
        picks.assign_attribute(1, -1);
        assert_eq!(
            picks.attributes().collect::<Vec<_>>(),
            [(4, 3)],
            "a refunded attribute is gone"
        );
        picks.assign_ability(100011);
        picks.assign_ability(100012);
        picks.assign_ability(100011);
        assert_eq!(picks.abilities(), [100011, 100012]);
        picks.assign_ability(-100011);
        assert_eq!(picks.abilities(), [100012]);
        picks.assign_ability(-999);
        assert_eq!(
            picks.abilities(),
            [100012],
            "taking back what was never taken changes nothing"
        );
        picks.assign_attribute(2, 1);
        assert_eq!(picks.attributes().map(|a| a.0).collect::<Vec<_>>(), [2, 4]);
    }

    /// A character written and read back is the same character, with the reader's one quirk: a portrait float equal to
    /// an earlier one is dropped and the rest shift down (0x007BA7F0), so a seeded character whose seven values repeat has
    /// no portrait to put on the screen. Abilities are listed once.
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
            preset: written.preset.clone(),
        });
        assert_eq!(read, written);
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

    /// A seeded character picked in the list is put on the screen through the screen's own choices, gender first and the
    /// background last, only the last asking for the paper creature to be rebuilt (0x007BB3A0): the script sees the same
    /// events as for a player's picks, with nothing to undo.
    #[test]
    fn a_seeded_character_is_chosen_as_a_player_chooses() {
        let seeded = CharData {
            gender: 2,
            race: 1,
            class: 3,
            background: 5,
            ..CharData::default()
        };
        let selects = seeded.seeded_selects();
        let kinds: Vec<_> = selects.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            [
                SelectKind::Gender,
                SelectKind::Race,
                SelectKind::Class,
                SelectKind::Background
            ]
        );
        assert_eq!(
            selects.iter().map(|s| s.update).collect::<Vec<_>>(),
            [false, false, false, true]
        );
        assert_eq!(selects[1].events(), vec![vec![1, 1]], "no old choice to unselect");
    }

    /// The head preset a file names is found in the race and gender's list, and the slider's value gives its name back
    /// (0x007B4210, 0x007BE490): out of range, nothing.
    #[test]
    fn the_preset_slider_and_its_name_agree() {
        let heads: Vec<String> = ["A", "B", "C"].map(String::from).to_vec();
        assert_eq!(preset_index(&heads, "B"), Some(1));
        assert_eq!(preset_index(&heads, "Z"), None);
        assert_eq!(preset_name(&heads, 1.0), "B");
        assert_eq!(preset_name(&heads, 1.6), "C");
        assert_eq!(preset_name(&heads, 7.0), "");
        assert_eq!(preset_name(&heads, -1.0), "");
    }

    /// A save's portrait is overwritten by the paper creature's, only if the save has one (0x007FECF0).
    #[test]
    fn the_paper_portrait_is_saved_over_the_saves_own() {
        let mine = PortraitRecord {
            pitch: 1.0,
            ..PortraitRecord::default()
        };
        let mut theirs = PortraitRecord::default();
        assert!(mine.save_into(Some(&mut theirs)));
        assert_eq!(theirs, mine);
        assert!(!mine.save_into(None));
    }

    /// The character file goes in the hero's folder, named by the hero (0x007371C0), or "Hero" where none is found; a name
    /// the file system cannot hold writes nothing, as the engine's failed `fopen` does.
    #[test]
    fn the_character_file_is_named_by_the_hero() {
        let dir = std::path::Path::new("players");
        assert_eq!(
            chr_path(dir, "Tester", Some("Tester")),
            Some(dir.join("Tester").join("Tester.chr"))
        );
        assert_eq!(chr_path(dir, "Hero", None), Some(dir.join("Hero").join("Hero.chr")));
        assert_eq!(chr_path(dir, "Hero", Some("../x")), None);
    }

    /// The gender is one event with its new value; the specialization's message carries no old value (0x00736760, 0x00736B80).
    #[test]
    fn gender_and_specialization_raise_one_event() {
        assert_eq!(
            Select::parse(SelectKind::Gender, &["1", "2", "1", "1"]).events(),
            vec![vec![1]]
        );
        assert_eq!(
            Select::parse(SelectKind::Specialization, &["1", "7", "1"]).events(),
            vec![vec![7]]
        );
        assert!(
            Select::parse(SelectKind::Specialization, &["1", "0", "1"])
                .events()
                .is_empty()
        );
    }
}
