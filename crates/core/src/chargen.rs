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
