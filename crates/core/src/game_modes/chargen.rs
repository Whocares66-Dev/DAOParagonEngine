//! A character made as the character creation screen makes one (DAOLib dev/CHARGEN.md, lib-agent-2's reading of
//! GUICharGen): each choice an event run at once on the module, the module its creator and the hero object 0, in the
//! screen's order: start, gender, race, class, background, voice, attributes, abilities, name, end. sys_chargen
//! (through sp_module and module_core) applies each to the hero; its end sends the module MODULE_CHARGEN_DONE, whose
//! Campaign_ChargenDone asks for the origin's area (`World::ask_area_transition`) once the dispatcher delivers it. This
//! is what the choices are and the events they make; the app (`paragon`, scripting/chargen.rs) runs them on the script
//! world.

use crate::game_modes::chargen::gui_char_gen::UNNAMED_HERO;

pub mod cc_player;
pub mod gui_char_gen;
pub mod gui_char_gen_base;
pub mod gui_level_up;
pub mod gui_paperdoll;
pub mod sound_set_messages;

/// A character made as the character creation screen makes one (DAOLib dev/CHARGEN.md, lib-agent-2's
/// reading of GUICharGen): each choice an event run at once on the module, the module its creator
/// and the hero object 0, in the screen's order: start, gender, race, class, background, voice,
/// attributes, abilities, name, end. sys_chargen (through sp_module and module_core) applies each
/// to the hero; its end sends the module MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for the
/// origin's area (`World::ask_area_transition`) once the dispatcher delivers it.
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

/// The screen's first events, in its order: the choices of gender, race, class and background.
pub const CHOICES: [i32; 5] = [
    CHARGEN_START,
    CHARGEN_GENDER,
    CHARGEN_RACE,
    CHARGEN_CLASS,
    CHARGEN_BACKGROUND,
];

impl Chargen {
    /// `CharGenEnd`'s int 1, the movie's exit point (DAOLib dev/CHARGEN.md, "CharGenEnd's int 1"): 1 BASIC, the Quick
    /// Play, where sys_chargen levels the character automatically (`AL_DoAutoLevelUp` spends the points left by its
    /// tables); 2 ADVANCED, every page, where the player has spent them and nothing is levelled for him. A character
    /// with nothing spent by its maker is a Quick Play's.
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
                .map(|(a, p)| (crate::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES, vec![*a, *p], vec![])),
        );
        // int 1 is 0 for a skill, talent or spell (sys_chargen spends properties 35 / 36), 1 only for a specialization.
        steps.extend(
            self.abilities
                .iter()
                .map(|a| (crate::gui::levelup::CHARGEN_ASSIGN_ABILITIES, vec![*a, 0], vec![])),
        );
        let name = if self.name.is_empty() {
            UNNAMED_HERO.to_owned()
        } else {
            self.name.clone()
        };
        steps.push((CHARGEN_NAME, vec![], vec![name]));
        steps
    }
}

/// What the paperdoll keeps of the player's picks while the screen is up, for the character file it writes
/// (`GUIPaperdoll`'s `CharData`, 0x007B7A60: the attribute points at +0xDC, the abilities at +0xF0; DAOLib
/// dev/CHARGEN.md). The screen's own handlers (0x007FCD90, 0x007FCE60) raise the script events; the paperdoll listens
/// to the same messages and keeps this.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    /// Points spent per attribute id, in the id's order (a `std::map`): a refund to zero takes the entry out.
    attributes: std::collections::BTreeMap<u32, i32>,
    /// The abilities taken, each once, in the order they were taken.
    abilities: Vec<u32>,
}

impl Picks {
    /// `CharGenAssignAttribute <creature> <attribute> <points>` as the paperdoll takes it
    /// (`HandleMessage_CharGenAssignAttribute` 0x007B70C0): the points are added to the attribute's (negative for a
    /// refund) and an entry that comes to 0 is erased; an attribute not there yet is inserted with the points as given,
    /// even 0. The sum is a 32-bit add that wraps (`ADD EDX,[ESI+0x10]` 0x007B7139).
    pub fn assign_attribute(&mut self, attribute: u32, points: i32) {
        match self.attributes.get_mut(&attribute) {
            Some(total) => {
                *total = total.wrapping_add(points);
                if *total == 0 {
                    self.attributes.remove(&attribute);
                }
            }
            None => {
                self.attributes.insert(attribute, points);
            }
        }
    }

    /// `CharGenAssignAbility <creature> <ability> <kind>` as the paperdoll takes it (0x007B8900): a negative id takes
    /// the ability back (its absolute value is removed), any other is added once. The kind (the message's +0xC) is not
    /// read.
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
