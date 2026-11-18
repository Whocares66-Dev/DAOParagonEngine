//! A character made as the character creation screen makes one (DAOLib dev/CHARGEN.md, lib-agent-2's reading of GUICharGen): each
//! choice an event run at once on the module, the module its creator and the hero object 0, in the screen's order: start,
//! gender, race, class, background, voice, attributes, abilities, name, end. sys_chargen (through sp_module and module_core)
//! applies each to the hero; its end sends the module MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for the origin's
//! area (`World::ask_area_transition`) once the dispatcher delivers it. This is what the choices are and the events they make; the
//! app (`paragon`, scripting/chargen.rs) runs them on the script world.

use crate::game_modes::chargen::gui_char_gen::UNNAMED_HERO;

pub mod cc_player;
pub mod gui_char_gen;
pub mod gui_char_gen_base;
pub mod gui_level_up;
pub mod gui_paperdoll;
pub mod sound_set_messages;
#[cfg(test)]
pub(crate) mod tests_support;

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
    /// an attribute not there yet is inserted with the points as given, even 0. The sum is a 32-bit add that wraps
    /// (`ADD EDX,[ESI+0x10]` 0x007B7139).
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_modes::chargen::gui_char_gen::SelectAppearanceAndSoundSet;
    use crate::game_modes::chargen::gui_char_gen::handle_message_char_gen_select_appearance_and_sound_set;
    use crate::game_modes::chargen::gui_char_gen_base::AssignAbility;
    use crate::game_modes::chargen::gui_char_gen_base::AssignAttribute;
    use crate::game_modes::chargen::gui_paperdoll::CharData;
    use crate::game_modes::chargen::gui_paperdoll::CharFields;
    use crate::game_modes::chargen::gui_paperdoll::PortraitRecord;
    use crate::game_modes::chargen::tests_support::load_seeded;
    use crate::game_modes::chargen::tests_support::seeded_file;
    use crate::game_modes::chargen::tests_support::voice_event;
    use crate::game_modes::chargen::tests_support::written_hero;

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
                crate::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES,
                crate::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES,
                crate::gui::levelup::CHARGEN_ASSIGN_ABILITIES,
                crate::gui::levelup::CHARGEN_ASSIGN_ABILITIES,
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

    /// The attributes are written by ascending id whatever order they were assigned in, each with its points, and the
    /// abilities in the order they were taken (0x007BF6A4 to 0x007BF800, 0x007BF5A9 to 0x007BF637).
    #[test]
    fn the_written_picks_are_attributes_by_id_and_abilities_as_taken() {
        let mut picks = Picks::default();
        picks.assign_attribute(5, 1);
        picks.assign_attribute(2, 3);
        picks.assign_attribute(4, 2);
        picks.assign_ability(30);
        picks.assign_ability(10);
        picks.assign_ability(20);
        let written =
            CharData::for_writing(Some(written_hero()), true, &picks, &PortraitRecord::default(), "").unwrap();
        assert_eq!(written.attribute_ids, [2, 4, 5]);
        assert_eq!(written.attribute_points, [3, 2, 1]);
        assert_eq!(written.abilities, [30, 10, 20]);
    }

    /// 0x007FCD90: the event is ASSIGN_ATTRIBUTES (`[event+0x20] = 0x32`, 0x007FCE0C).
    #[test]
    fn an_attribute_assignment_raises_assign_attributes() {
        let e = AssignAttribute::parse(&["130", "1", "3"]).handle_message(9);
        assert_eq!(e.kind, crate::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES);
    }

    /// 0x00736E10: the event goes from the module to the module (`PUSH EDI` twice at 0x00736EBE, EDI the module).
    #[test]
    fn the_voice_choice_goes_from_the_module_to_the_module() {
        let w = crate::world::World::default();
        let m = SelectAppearanceAndSoundSet::parse(&["130", "0", "pc_f_a"]);
        let steps = handle_message_char_gen_select_appearance_and_sound_set(&w, &m, true);
        let e = voice_event(&steps);
        assert_eq!((e.creator, e.target), (w.module(), w.module()));
    }

    /// 0x00736E10: with no module (0x00736E47) the event is still made and delivered, from and to OBJECT_INVALID
    /// (`OR EDI,0xFFFFFFFF` at 0x00736E3D).
    #[test]
    fn the_voice_choice_without_a_module_goes_to_object_invalid() {
        let mut w = crate::world::World::default();
        let module = w.module();
        w.destroy(module);
        let m = SelectAppearanceAndSoundSet::parse(&["130", "0", "pc_f_a"]);
        let steps = handle_message_char_gen_select_appearance_and_sound_set(&w, &m, true);
        let e = voice_event(&steps);
        assert_eq!(e.kind, CHARGEN_VOICE);
        assert_eq!(
            (e.creator, e.target),
            (
                crate::scripting::value::OBJECT_INVALID,
                crate::scripting::value::OBJECT_INVALID
            )
        );
    }

    /// 0x00736E10: object 0 is the message's creature (+4, 0x00736E86 to `SetObject(0)` 0x00736E96), not the hero, and
    /// an id above i32's range or a negative one is passed on as its bits.
    #[test]
    fn the_voice_choice_is_for_the_messages_creature() {
        let w = crate::world::World::default();
        let e = |tokens: &[&str]| {
            let m = SelectAppearanceAndSoundSet::parse(tokens);
            voice_event(&handle_message_char_gen_select_appearance_and_sound_set(&w, &m, false)).clone()
        };
        let one = e(&["130", "0", "pc_f_a"]);
        assert_eq!(one.objects, vec![130]);
        let other = w.hero().wrapping_add(1).to_string();
        assert_eq!(e(&[&other, "0", "x"]).objects, vec![w.hero().wrapping_add(1)]);
        assert_eq!(e(&["4294967295", "0", "x"]).objects, vec![0xFFFF_FFFF]);
        assert_eq!(e(&["-2", "0", "x"]).objects, vec![0xFFFF_FFFE]);
    }

    /// 0x00736E10: string 0 is the message's string (+0xC, 0x00736E9B to `SetString(0)` 0x00736EAA) and the event has
    /// no ints: the +8 dword is never read.
    #[test]
    fn the_voice_choice_carries_the_set_and_no_ints() {
        let w = crate::world::World::default();
        for second in ["0", "7"] {
            let m = SelectAppearanceAndSoundSet::parse(&["130", second, "pc_m_b"]);
            let steps = handle_message_char_gen_select_appearance_and_sound_set(&w, &m, false);
            let e = voice_event(&steps);
            assert_eq!(e.strings, vec!["pc_m_b".to_owned()]);
            assert!(e.ints.is_empty());
        }
    }

    /// 0x00736E10: the message is always handled (`MOV AL,1` at 0x00736EDF): with no module and no paperdoll it still
    /// has its event delivered.
    #[test]
    fn the_voice_choice_is_always_handled() {
        let mut w = crate::world::World::default();
        let module = w.module();
        w.destroy(module);
        let m = SelectAppearanceAndSoundSet::parse(&[]);
        let steps = handle_message_char_gen_select_appearance_and_sound_set(&w, &m, false);
        let e = voice_event(&steps);
        assert_eq!(e.objects, vec![0]);
        assert_eq!(e.strings, vec![String::new()]);
    }

    /// 0x007FCE60: with a module the event is ASSIGN_ABILITIES (`[event+0x20] = 0x33`, 0x007FCEF7).
    #[test]
    fn an_ability_assignment_raises_assign_abilities() {
        let w = crate::world::World::default();
        let e = AssignAbility::parse(&["130", "5", "0"]).handle_message(&w).unwrap();
        assert_eq!(e.kind, crate::gui::levelup::CHARGEN_ASSIGN_ABILITIES);
    }

    /// `HandleMessage_CharGenAssignAttribute` (0x007B70C0): an attribute not kept yet is inserted with the message's
    /// points as they are (0x005195F0 at 0x007B7100), a negative or a zero amount too: only an existing entry's total is
    /// tested for 0.
    #[test]
    fn a_new_attribute_is_inserted_with_its_points_as_given() {
        let mut picks = Picks::default();
        picks.assign_attribute(3, 2);
        picks.assign_attribute(5, -1);
        picks.assign_attribute(6, 0);
        assert_eq!(picks.attributes().collect::<Vec<_>>(), [(3, 2), (5, -1), (6, 0)]);
    }

    /// 0x007B70C0: a kept attribute's points are added to (0x007B7139), a negative amount taking points back.
    #[test]
    fn a_kept_attribute_adds_the_points() {
        let mut picks = Picks::default();
        picks.assign_attribute(3, 2);
        picks.assign_attribute(3, 3);
        assert_eq!(picks.attributes().collect::<Vec<_>>(), [(3, 5)]);
        picks.assign_attribute(3, -1);
        assert_eq!(picks.attributes().collect::<Vec<_>>(), [(3, 4)]);
    }

    /// 0x007B70C0: a kept attribute whose total comes to exactly 0 is erased (0x007B7149, 0x0050B600 at 0x007B7158); one
    /// that does not stays, even below 0. A kept 0 given 0 more is erased.
    #[test]
    fn a_kept_attribute_that_comes_to_zero_is_erased() {
        let mut picks = Picks::default();
        picks.assign_attribute(3, 2);
        picks.assign_attribute(3, -2);
        assert_eq!(picks.attributes().count(), 0);
        picks.assign_attribute(4, 1);
        picks.assign_attribute(4, -3);
        assert_eq!(picks.attributes().collect::<Vec<_>>(), [(4, -2)]);
        picks.assign_attribute(6, 0);
        picks.assign_attribute(6, 0);
        assert_eq!(picks.attributes().collect::<Vec<_>>(), [(4, -2)]);
    }

    /// 0x007B70C0: the sum is a 32-bit add that wraps (`ADD EDX,[ESI+0x10]` 0x007B7139); a wrap to 0 erases the entry.
    #[test]
    fn the_attribute_sum_wraps() {
        let mut picks = Picks::default();
        picks.assign_attribute(3, i32::MAX);
        picks.assign_attribute(3, 1);
        assert_eq!(picks.attributes().collect::<Vec<_>>(), [(3, i32::MIN)]);
        picks.assign_attribute(3, i32::MIN);
        assert_eq!(picks.attributes().count(), 0);
    }

    /// 0x007B70C0: the map (+0xDC, a `std::map<unsigned int, int>`) lists the attributes by id, unsigned, whatever order
    /// they were spent in: an id with its top bit set comes after the small ones.
    #[test]
    fn attributes_are_listed_by_unsigned_id() {
        let mut picks = Picks::default();
        picks.assign_attribute(u32::MAX, 1);
        picks.assign_attribute(6, 1);
        picks.assign_attribute(1, 1);
        assert_eq!(picks.attributes().map(|a| a.0).collect::<Vec<_>>(), [1, 6, u32::MAX]);
    }

    /// 0x007B70C0: every message is taken (AL = 1 at 0x007B7107 and 0x007B7160): the attribute is recorded whether it was
    /// new or kept, and one assignment touches no other attribute.
    #[test]
    fn every_attribute_assignment_is_taken() {
        let mut picks = Picks::default();
        picks.assign_attribute(2, 1);
        picks.assign_attribute(4, 1);
        picks.assign_attribute(2, 1);
        assert_eq!(picks.attributes().collect::<Vec<_>>(), [(2, 2), (4, 1)]);
    }

    /// `HandleMessage_CharGenAssignAbility` (0x007B8900): a negative id (JGE at 0x007B890D not taken) takes back the
    /// ability its negation names (NEG 0x007B890F, `VectorRemoveValue` 0x004E9640).
    #[test]
    fn a_negative_ability_takes_it_back() {
        let mut picks = Picks::default();
        picks.assign_ability(12);
        picks.assign_ability(-12);
        assert!(picks.abilities().is_empty());
    }

    /// 0x007B8900: the removal is `std::remove` then `erase` (0x004E9640): the others keep their order, and taking back one
    /// never taken changes nothing.
    #[test]
    fn taking_an_ability_back_keeps_the_others_in_order() {
        let mut picks = Picks::default();
        for a in [5, 7, 9] {
            picks.assign_ability(a);
        }
        picks.assign_ability(-7);
        assert_eq!(picks.abilities(), [5, 9]);
        picks.assign_ability(-8);
        assert_eq!(picks.abilities(), [5, 9]);
    }

    /// 0x007B8900: a positive id is pushed only where the list does not hold it yet (`VectorContains` 0x008663A0 at
    /// 0x007B8935, `push_back` at 0x007B8941): each once, in the order first taken.
    #[test]
    fn an_ability_is_kept_once_in_the_order_taken() {
        let mut picks = Picks::default();
        for a in [9, 5, 9, 7, 5] {
            picks.assign_ability(a);
        }
        assert_eq!(picks.abilities(), [9, 5, 7]);
        picks.assign_ability(-5);
        picks.assign_ability(5);
        assert_eq!(picks.abilities(), [9, 7, 5], "taken again, it goes last");
    }

    /// 0x007B8900: 0 is not negative (JGE at 0x007B890D taken), so it is added like any other id, once.
    #[test]
    fn ability_zero_is_added() {
        let mut picks = Picks::default();
        picks.assign_ability(0);
        picks.assign_ability(0);
        assert_eq!(picks.abilities(), [0]);
    }

    /// 0x007B8900: i32::MIN negates to itself (NEG at 0x007B890F), so 0x80000000 is the dword taken back.
    #[test]
    fn the_most_negative_ability_takes_back_its_bits() {
        let mut picks = Picks::default();
        picks.assign_ability(7);
        picks.assign_ability(i32::MIN);
        assert_eq!(picks.abilities(), [7]);
        assert!(!picks.abilities().contains(&0x8000_0000));
    }

    /// 0x007B8900: every message is taken (AL = 1 at 0x007B8925 and 0x007B8947), whatever its kind (+0xC, never read):
    /// the ability alone decides.
    #[test]
    fn every_ability_assignment_is_taken() {
        let mut picks = Picks::default();
        picks.assign_ability(3);
        picks.assign_ability(-4);
        picks.assign_ability(4);
        assert_eq!(picks.abilities(), [3, 4]);
    }

    /// `ReadCharFile` (0x007BA7F0): an ability is pushed only where the list does not hold it yet (IndexOf at 0x007BAC9A,
    /// push at 0x007BACAB): later repeats go, the order of first sight stays.
    #[test]
    fn read_char_file_0x007ba7f0_lists_each_ability_once_in_first_order() {
        let read = CharData::from_read(CharFields {
            abilities: vec![9, 4, 9, 7, 4],
            ..CharFields::default()
        });
        assert_eq!(read.abilities, [9, 4, 7]);
    }

    /// 0x007BB090: with the gate open, one record per file listed, in the list's order, each added at the end.
    #[test]
    fn seeded_list_holds_one_record_per_file_in_order() {
        let mut seeded = Vec::new();
        load_seeded(
            &mut seeded,
            true,
            [
                Some(seeded_file("A", 1)),
                Some(seeded_file("B", 2)),
                Some(seeded_file("C", 3)),
            ],
        );
        assert_eq!(seeded.len(), 3);
        let names: Vec<&str> = seeded.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "C"]);
        assert_eq!(seeded.iter().map(|c| c.race).collect::<Vec<_>>(), [1, 2, 3]);
    }
}

/// Contracts of a new game's reset and of the hero's import in character creation, through core's public API alone.
///
/// Each test is named for the exe function it pins and cites the instruction that sets the rule. The creation screen's
/// messages (`CharGenResetCreature` 0x00738410, `UpdateHeroAppearance` 0x00738550, `ImportHero` 0x007386B0) are pinned
/// through their handlers' steps and answers, and what they call at the handler's call.
#[cfg(test)]
mod chargen_tests {
    use crate::game::party::membership::members as party_members;
    use crate::game::party::membership::set_follower_state;
    use crate::game_modes::chargen::cc_player::IMPORT_HERO;
    use crate::game_modes::chargen::cc_player::SavedHero;
    use crate::game_modes::chargen::cc_player::create_hero_from_chargen;
    use crate::game_modes::chargen::cc_player::reset_for_char_gen;
    use crate::game_modes::chargen::gui_char_gen_base::CHAR_GEN_END_HERO_EXIT;
    use crate::game_modes::chargen::gui_char_gen_base::CHAR_GEN_END_TELEMETRY_GROUP;
    use crate::game_modes::chargen::gui_char_gen_base::CHAR_GEN_END_TELEMETRY_KIND;
    use crate::game_modes::chargen::gui_char_gen_base::CHAR_GEN_END_TELEMETRY_VALUE;
    use crate::game_modes::chargen::gui_char_gen_base::CharGenEnd;
    use crate::game_modes::chargen::gui_char_gen_base::CharGenEndStep as End;
    use crate::game_modes::chargen::gui_char_gen_base::handle_message_char_gen_end_message as end;
    use crate::gui::views::HeroEntry;
    use crate::gui::views::SaveView;
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_BACKGROUND_DEFAULTS_INDEX;
    use crate::scripting::commands::names::START_CHAR_GEN;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `FOLLOWER_STATE_AVAILABLE` (script.ldf): in the pool, not in the active party.
    const AVAILABLE: i32 = 2;
    /// script.ldf's `EVENT_TYPE_ENTER`, which a hero's entry raises to the module.
    const ENTER: i32 = 8;

    fn saved() -> SavedHero {
        SavedHero {
            has_hero: true,
            has_party: true,
        }
    }

    /// `CCPlayer::ResetForCharGen` (0x0069E120), which `CharGenResetCreature` (0x00738410) runs at 0x0073848E as creation's
    /// first scene starts: only a fresh hero, a new party and zero play time (`ResetPlayTime` 0x0069D2B0, the call at 0x0069E124,
    /// whatever was played before) are left. The old hero (0x0069E141 not taken),
    /// the pool's followers with what they own (`DestroyParty` 0x0069DDA0, 0x0069DE70), the party object and its money and
    /// plots are gone; the map's settings are a new party's (`CreateParty` 0x0069D200); the new hero is the one the world
    /// calls the hero, alone in the party, and its ENTER is queued to the module (`RaiseEntryEvents` 0x0069DA70).
    #[test]
    fn reset_for_chargen_0x0069e120_leaves_only_a_fresh_hero() {
        let mut w = World::default();
        w.tick(30.0);
        let old = w.hero();
        let follower = w.add(ObjectType::Creature, "alistair", "gen00fl_alistair", 1, Vec3::ZERO);
        set_follower_state(&mut w, follower, 1);
        let aoe = w.add(ObjectType::AreaOfEffect, "aura", "", 1, Vec3::ZERO);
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

        assert_eq!(laid_on, Some(hero), "the new hero's template is laid over it");
        assert_eq!(w.hero(), hero);
        assert_ne!(hero, old, "a new creature, not the old one kept");
        for gone in [old, follower, aoe, party] {
            assert!(w.get(gone).is_none(), "{gone} is deleted");
        }
        assert!(w.is_hero(hero));
        assert_eq!(w.money(hero), 0, "a new party's purse");
        assert!(w.plots.write_to_save().is_empty(), "a new party's plot manager");
        assert_eq!((w.map_zoom, w.legend_visible), (1.0, false), "CreateParty 0x0069D200");
        assert_eq!(party_members(&w), [hero]);
        assert_eq!(w.play_time() as i32, 0);
        assert!(w.has_queued(ENTER));
    }

    /// `CharGenResetCreature` (0x00738410): the screen's creature (+0xC0, stored at 0x007384BE) is the party's hero read
    /// after `ResetForCharGen` (`CCParty::GetHero` at 0x0073849C), so the new hero, never the one the reset deleted.
    #[test]
    fn char_gen_reset_creature_0x007384be_the_screens_creature_is_the_new_hero() {
        let mut w = World::default();
        let old = w.hero();
        crate::game_modes::chargen::gui_char_gen::handle_message_char_gen_reset_creature_message(&mut w, |_, _| true);
        let hero = w.hero();
        assert_ne!(hero, old);
        assert!(w.get(hero).is_some_and(|h| h.kind == ObjectType::Creature));
        assert!(w.get(old).is_none());
    }

    /// `CharGenResetCreature` (0x00738410): `CharGenCreature` is cleared first (`ClearObject` at 0x00738466), before the
    /// paperdoll's refresh (0x007384C4) and the token's publication (0x00738510).
    #[test]
    fn char_gen_reset_creature_0x00738466_clears_the_token_first() {
        use crate::game_modes::chargen::gui_char_gen::ResetCreatureStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_char_gen_reset_creature_message;
        let mut w = World::default();
        let steps = handle_message_char_gen_reset_creature_message(&mut w, |_, _| true);
        assert_eq!(steps.first(), Some(&ResetCreatureStep::ClearCharGenCreature));
        assert_eq!(steps.len(), 3);
        assert!(matches!(steps[1], ResetCreatureStep::RefreshPaperdoll(_)));
        assert!(matches!(steps[2], ResetCreatureStep::SetCharGenCreature(_)));
    }

    /// `CharGenResetCreature` (0x00738410) resets the player for creation (`ResetForCharGen` 0x0069E120 at 0x0073848E):
    /// the play time is back to 0, the old hero and the old party are deleted, a new party holds the new hero alone, and
    /// the default template is asked for once, over the new hero.
    #[test]
    fn char_gen_reset_creature_0x0073848e_resets_the_player_for_creation() {
        let mut w = World::default();
        w.tick(30.0);
        let (old, party) = (w.hero(), w.party());
        let mut laid_on = Vec::new();
        crate::game_modes::chargen::gui_char_gen::handle_message_char_gen_reset_creature_message(&mut w, |_, h| {
            laid_on.push(h);
            true
        });
        assert_eq!(laid_on, [w.hero()]);
        assert!(w.get(old).is_none() && w.get(party).is_none());
        assert_ne!(w.party(), party);
        assert_eq!(party_members(&w), [w.hero()]);
        assert_eq!(w.play_time() as i32, 0);
    }

    /// `CharGenResetCreature` (0x00738410): the player is reset for creation (`ResetForCharGen` at 0x0073848E) before the
    /// hero is read, so the paperdoll is refreshed with the new hero (0x007384C4) and `CharGenCreature` published as it
    /// (0x00738510), the old hero and party deleted and the play time back to 0.
    #[test]
    fn char_gen_reset_creature_0x00738510_publishes_the_new_hero() {
        use crate::game_modes::chargen::gui_char_gen::ResetCreatureStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_char_gen_reset_creature_message;
        let mut w = World::default();
        w.tick(30.0);
        let (old, party) = (w.hero(), w.party());
        let mut laid_on = None;
        let steps = handle_message_char_gen_reset_creature_message(&mut w, |_, h| {
            laid_on = Some(h);
            true
        });
        let hero = w.hero();
        assert_eq!(laid_on, Some(hero));
        assert_ne!(hero, old);
        assert!(w.get(old).is_none() && w.get(party).is_none());
        assert_eq!(w.play_time() as i32, 0);
        assert_eq!(
            steps,
            [
                ResetCreatureStep::ClearCharGenCreature,
                ResetCreatureStep::RefreshPaperdoll(hero),
                ResetCreatureStep::SetCharGenCreature(hero),
            ]
        );
    }

    /// `UpdateHeroAppearance` (0x00738550): `CharGenCreature` is cleared (0x007385A6) before the import is asked
    /// (0x007385DE), and the steps after it come in the exe's order: the paperdoll's refresh (0x00738624), then the
    /// token's publication (0x00738670).
    #[test]
    fn update_hero_appearance_0x007385a6_clears_the_token_before_the_import() {
        use crate::game_modes::chargen::gui_char_gen::UpdateHeroAppearanceStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message;
        let mut w = World::default();
        let update = handle_message_update_hero_appearance_message(&mut w, 0, |_, _| true);
        assert_eq!(
            update.steps.first(),
            Some(&UpdateHeroAppearanceStep::ClearCharGenCreature)
        );
        assert_eq!(update.steps.len(), 3);
        assert!(matches!(update.steps[1], UpdateHeroAppearanceStep::RefreshPaperdoll(_)));
        assert!(matches!(
            update.steps[2],
            UpdateHeroAppearanceStep::SetCharGenCreature(_)
        ));
    }

    /// `UpdateHeroAppearance` (0x00738550): the saves are listed again only where the message's third word is exactly 1
    /// (`CMP [EAX+0xC],1; SETZ` at 0x007385C0); 0, 2 and -1 list nothing again.
    #[test]
    fn update_hero_appearance_0x007385c0_refreshes_the_saves_only_for_one() {
        use crate::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message;
        for (word, refresh) in [(1, true), (0, false), (2, false), (-1, false)] {
            let mut w = World::default();
            let mut asked = None;
            handle_message_update_hero_appearance_message(&mut w, word, |_, r| {
                asked = Some(r);
                true
            });
            assert_eq!(asked, Some(refresh), "third word {word}");
        }
    }

    /// `UpdateHeroAppearance` (0x00738550): a failed import (`JNZ` at 0x007385E5 not taken) answers the message unhandled,
    /// with the token left cleared and no refresh or publication.
    #[test]
    fn update_hero_appearance_0x007385e5_a_failed_import_is_unhandled() {
        use crate::game_modes::chargen::gui_char_gen::UpdateHeroAppearanceStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message;
        let mut w = World::default();
        let update = handle_message_update_hero_appearance_message(&mut w, 1, |_, _| false);
        assert!(!update.handled);
        assert_eq!(update.steps, [UpdateHeroAppearanceStep::ClearCharGenCreature]);
    }

    /// `UpdateHeroAppearance` (0x00738550): after a done import the paperdoll is refreshed with the party's hero as the
    /// import left it (`CCParty::GetHero` at 0x0073860B, `Refresh(hero, 0, 1)` at 0x00738624), not the hero there before.
    #[test]
    fn update_hero_appearance_0x00738624_refreshes_the_paperdoll_with_the_imported_hero() {
        use crate::game_modes::chargen::gui_char_gen::UpdateHeroAppearanceStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message;
        let mut w = World::default();
        let old = w.hero();
        let mut imported = None;
        let update = handle_message_update_hero_appearance_message(&mut w, 0, |w, _| {
            let hero = reset_for_char_gen(w, |_, _| true);
            imported = Some(hero);
            true
        });
        let imported = imported.unwrap();
        assert_ne!(imported, old);
        assert_eq!(update.steps[1], UpdateHeroAppearanceStep::RefreshPaperdoll(imported));
    }

    /// `UpdateHeroAppearance` (0x00738550): `CharGenCreature` is published (`SetObject` at 0x00738670) as the hero the
    /// paperdoll was just given (ESI, read once at 0x00738613), after that refresh (0x00738624): clear, refresh, publish.
    #[test]
    fn update_hero_appearance_0x00738670_publishes_the_imported_hero_after_the_refresh() {
        use crate::game_modes::chargen::gui_char_gen::UpdateHeroAppearanceStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message;
        let mut w = World::default();
        let update = handle_message_update_hero_appearance_message(&mut w, 0, |w, _| {
            reset_for_char_gen(w, |_, _| true);
            true
        });
        let hero = w.hero();
        assert_eq!(
            update.steps,
            [
                UpdateHeroAppearanceStep::ClearCharGenCreature,
                UpdateHeroAppearanceStep::RefreshPaperdoll(hero),
                UpdateHeroAppearanceStep::SetCharGenCreature(hero),
            ]
        );
    }

    /// `UpdateHeroAppearance` (0x00738550): a done import answers the message handled (`MOV AL,1` at 0x00738697),
    /// whatever its third word was.
    #[test]
    fn update_hero_appearance_0x00738697_a_done_import_is_handled() {
        use crate::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message;
        for word in [0, 1, 2] {
            let mut w = World::default();
            assert!(
                handle_message_update_hero_appearance_message(&mut w, word, |_, _| true).handled,
                "third word {word}"
            );
        }
    }

    /// `UpdateHeroAppearance` (0x00738550) over `CreateHeroFromChargen` (0x0069DF10, reached through the call at
    /// 0x007385DE with the looks alone, `PUSH 0x1` at 0x007385DA): the hero the import made in the old one's place is the
    /// one refreshed and published, the old hero is gone, and the module is told nothing (0x0069E073 taken). An import
    /// whose save lacks the party's record (0x0069DF70) leaves the old hero and the message unhandled.
    #[test]
    fn update_hero_appearance_0x007385de_carries_the_hero_create_hero_from_chargen_made() {
        use crate::game_modes::chargen::gui_char_gen::UpdateHeroAppearanceStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message;
        let mut w = World::default();
        let old = w.hero();
        let update = handle_message_update_hero_appearance_message(&mut w, 0, |w, _| {
            create_hero_from_chargen(w, saved(), true, |_, _| true, |_| {})
        });
        let hero = w.hero();
        assert_ne!(hero, old);
        assert!(w.get(old).is_none() && w.get(hero).is_some());
        assert!(update.handled);
        assert_eq!(
            update.steps[1..],
            [
                UpdateHeroAppearanceStep::RefreshPaperdoll(hero),
                UpdateHeroAppearanceStep::SetCharGenCreature(hero),
            ]
        );
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER));

        let mut w = World::default();
        let old = w.hero();
        let no_party = SavedHero {
            has_hero: true,
            has_party: false,
        };
        let update = handle_message_update_hero_appearance_message(&mut w, 0, |w, _| {
            create_hero_from_chargen(w, no_party, true, |_, _| true, |_| {})
        });
        assert!(!update.handled);
        assert_eq!(update.steps, [UpdateHeroAppearanceStep::ClearCharGenCreature]);
        assert_eq!(w.hero(), old);
    }

    /// `ImportHero` (0x007386B0): `CharGenCreature` is cleared (0x00738717) before the import is asked (0x00738744), and
    /// the steps after it come in the exe's order: the paperdoll's refresh (0x00738785), then the token's registration
    /// (0x007387B0).
    #[test]
    fn import_hero_0x00738717_clears_the_token_before_the_import() {
        use crate::game_modes::chargen::gui_char_gen::ImportHeroStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_import_hero_message;
        let mut w = World::default();
        let hero = w.hero();
        let mut cleared_first = false;
        let import = handle_message_import_hero_message(&mut w, true, |_| {
            cleared_first = true;
            true
        });
        assert!(cleared_first);
        assert_eq!(
            import.steps,
            [
                ImportHeroStep::ClearCharGenCreature,
                ImportHeroStep::RefreshPaperdoll(hero),
                ImportHeroStep::SetCharGenCreature(hero),
            ]
        );
    }

    /// `ImportHero` (0x007386B0): a failed import (`JNZ` at 0x0073874B not taken) answers the message unhandled, with the
    /// token left cleared and no refresh or registration.
    #[test]
    fn import_hero_0x0073874b_a_failed_import_is_unhandled() {
        use crate::game_modes::chargen::gui_char_gen::ImportHeroStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_import_hero_message;
        let mut w = World::default();
        let import = handle_message_import_hero_message(&mut w, true, |_| false);
        assert!(!import.handled);
        assert_eq!(import.steps, [ImportHeroStep::ClearCharGenCreature]);
    }

    /// `ImportHero` (0x007386B0) over `CreateHeroFromChargen` (0x0069DF10, reached through the call at 0x00738744 as a
    /// whole import, `PUSH 0x0` at 0x00738740): the hero the import made in the old one's place is the one refreshed and
    /// registered, the save's party is loaded and the module is told (IMPORT_HERO queued, 0x0069E0F3). An import whose
    /// save lacks the party's record (0x0069DF70) leaves the old hero and the message unhandled.
    #[test]
    fn import_hero_0x00738744_carries_the_hero_create_hero_from_chargen_made() {
        use crate::game_modes::chargen::gui_char_gen::ImportHeroStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_import_hero_message;
        let mut w = World::default();
        let old = w.hero();
        let mut party_loaded = false;
        let import = handle_message_import_hero_message(&mut w, true, |w| {
            create_hero_from_chargen(w, saved(), false, |_, _| true, |_| party_loaded = true)
        });
        let hero = w.hero();
        assert_ne!(hero, old);
        assert!(w.get(old).is_none() && w.get(hero).is_some());
        assert!(import.handled);
        assert_eq!(
            import.steps[1..],
            [
                ImportHeroStep::RefreshPaperdoll(hero),
                ImportHeroStep::SetCharGenCreature(hero),
            ]
        );
        assert!(party_loaded);
        assert!(w.has_queued(IMPORT_HERO));

        let mut w = World::default();
        let old = w.hero();
        let no_party = SavedHero {
            has_hero: true,
            has_party: false,
        };
        let import = handle_message_import_hero_message(&mut w, true, |w| {
            create_hero_from_chargen(w, no_party, false, |_, _| true, |_| {})
        });
        assert!(!import.handled);
        assert_eq!(import.steps, [ImportHeroStep::ClearCharGenCreature]);
        assert_eq!(w.hero(), old);
    }

    /// `ImportHero` (0x007386B0): the paperdoll is refreshed with the party's hero as the import left it (`CCParty::GetHero`
    /// at 0x00738763, `Refresh(hero, 0, 1)` at 0x00738785), not the hero there before.
    #[test]
    fn import_hero_0x00738785_refreshes_the_paperdoll_with_the_imported_hero() {
        use crate::game_modes::chargen::gui_char_gen::ImportHeroStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_import_hero_message;
        let mut w = World::default();
        let old = w.hero();
        let mut imported = None;
        let import = handle_message_import_hero_message(&mut w, true, |w| {
            imported = Some(reset_for_char_gen(w, |_, _| true));
            true
        });
        let imported = imported.unwrap();
        assert_ne!(imported, old);
        assert_eq!(import.steps[1], ImportHeroStep::RefreshPaperdoll(imported));
    }

    /// `ImportHero` (0x007386B0): with no paperdoll on the screen (+0x110 null, `JZ` at 0x0073877E) the refresh is skipped,
    /// yet the token is registered and the message handled.
    #[test]
    fn import_hero_0x0073877e_without_a_paperdoll_skips_only_the_refresh() {
        use crate::game_modes::chargen::gui_char_gen::ImportHeroStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_import_hero_message;
        let mut w = World::default();
        let hero = w.hero();
        let import = handle_message_import_hero_message(&mut w, false, |_| true);
        assert!(import.handled);
        assert_eq!(
            import.steps,
            [
                ImportHeroStep::ClearCharGenCreature,
                ImportHeroStep::SetCharGenCreature(hero)
            ]
        );
    }

    /// `ImportHero` (0x007386B0): `CharGenCreature` is registered as the party's hero after the import (`RegisterToken`
    /// at 0x007387B0), not the hero there before, and after the paperdoll's refresh (0x00738785): clear, refresh, register.
    #[test]
    fn import_hero_0x007387b0_registers_the_imported_hero_after_the_refresh() {
        use crate::game_modes::chargen::gui_char_gen::ImportHeroStep;
        use crate::game_modes::chargen::gui_char_gen::handle_message_import_hero_message;
        let mut w = World::default();
        let old = w.hero();
        let mut imported = None;
        let import = handle_message_import_hero_message(&mut w, true, |w| {
            imported = Some(reset_for_char_gen(w, |_, _| true));
            true
        });
        let imported = imported.unwrap();
        assert_ne!(imported, old);
        assert_eq!(
            import.steps,
            [
                ImportHeroStep::ClearCharGenCreature,
                ImportHeroStep::RefreshPaperdoll(imported),
                ImportHeroStep::SetCharGenCreature(imported),
            ]
        );
    }

    /// `ImportHero` (0x007386B0): a done import with its hero answers the message handled (`MOV AL,1` at 0x0073883D).
    #[test]
    fn import_hero_0x0073883d_a_done_import_is_handled() {
        use crate::game_modes::chargen::gui_char_gen::handle_message_import_hero_message;
        let mut w = World::default();
        assert!(handle_message_import_hero_message(&mut w, true, |_| true).handled);
    }

    /// `CharGenResetCreature` (0x00738410) gives the new hero to the paperdoll with its preset reloaded
    /// (`GUIPaperdoll::Refresh(hero, 1, 1)` 0x007B8470 at 0x007384C4): the slider is put at 0 (`FLDZ` at 0x007B84DD), so
    /// the head preset loaded is the list's first entry, whichever entry the slider stood on before.
    #[test]
    fn char_gen_reset_creature_0x007384c4_reloads_the_first_preset() {
        let heads = ["A".to_owned(), "B".to_owned(), "C".to_owned()];
        assert_eq!(crate::game_modes::chargen::gui_char_gen::preset_name(&heads, 2.0), "C");
        assert_eq!(crate::game_modes::chargen::gui_char_gen::preset_name(&heads, 0.0), "A");
    }

    /// `ResetForCharGen` with no hero to delete (0x0069E141 taken) still makes the party and the hero afresh.
    #[test]
    fn reset_for_chargen_0x0069e141_without_a_hero_still_makes_one() {
        let mut w = World::default();
        let old = w.hero();
        w.destroy(old);
        let hero = reset_for_char_gen(&mut w, |_, _| true);
        assert!(w.get(hero).is_some() && w.is_hero(hero));
    }

    /// `CCPlayer::CreateHeroFromChargen` (0x0069DF10) for a whole import (0x0069E02E not taken), which `ImportHero`
    /// (0x007386B0, the call at 0x00738744) makes: the saved hero takes creation's place with its party's save loaded, and the
    /// module is told, ENTER and IMPORT_HERO from the new hero (0x0069E0F3).
    #[test]
    fn import_hero_0x007386b0_replaces_the_hero_and_tells_the_module() {
        let mut w = World::default();
        let old = w.hero();
        let mut party_loaded = false;
        let made = create_hero_from_chargen(&mut w, saved(), false, |_, _| true, |_| party_loaded = true);
        assert!(made);
        assert_ne!(w.hero(), old);
        assert!(w.get(old).is_none());
        assert!(party_loaded, "CCParty::LoadFromSave 0x0062F320");
        assert!(w.has_queued(IMPORT_HERO) && w.has_queued(ENTER));
    }

    /// `UpdateHeroAppearance` (0x00738550, the call at 0x007385DE): the looks alone (0x0069E073 taken) replace the hero but
    /// load no party and tell the module nothing.
    #[test]
    fn update_hero_appearance_0x00738550_takes_the_looks_alone() {
        let mut w = World::default();
        let old = w.hero();
        let mut party_loaded = false;
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |_, _| true,
            |_| party_loaded = true
        ));
        assert_ne!(w.hero(), old);
        assert!(!party_loaded);
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER));
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a save without the hero's record or the party's (0x0069DF57, 0x0069DF70) changes
    /// nothing; a hero whose record cannot be laid over fails the import (0x0069E060) and the module hears nothing.
    #[test]
    fn create_hero_from_chargen_0x0069df57_without_its_records_or_its_hero_fails() {
        let mut w = World::default();
        let old = w.hero();
        let no_party = SavedHero {
            has_hero: true,
            has_party: false,
        };
        assert!(!create_hero_from_chargen(&mut w, no_party, false, |_, _| true, |_| {}));
        assert_eq!(w.hero(), old, "nothing deleted");
        assert!(!create_hero_from_chargen(&mut w, saved(), false, |_, _| false, |_| {}));
        assert!(!w.has_queued(IMPORT_HERO));
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a record that leaves the hero out of the party (0x0069DFC8 not taken) has it joined
    /// as the player, ACTIVE (0x0069E015) with player_core its script (0x0069DFCE).
    #[test]
    fn create_hero_from_chargen_0x0069e015_joins_a_hero_the_record_leaves_out() {
        let mut w = World::default();
        let made = create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |w, hero| {
                set_follower_state(w, hero, AVAILABLE);
                w.get_mut(hero).unwrap().script = "other".into();
                true
            },
            |_| {},
        );
        assert!(made);
        let hero = w.hero();
        assert_eq!(party_members(&w), [hero]);
        assert_eq!(w.get(hero).unwrap().script, "player_core");
    }

    /// `SaveLoadProxy::ResetForPregame` (0x006D0720): the start menu empties the chosen hero (0x006D077C, 0x006D07BA) and takes
    /// the list's first (0x006D086F); with no hero listed (0x006D07DB, 0x006D07E9 taken) the choice stays empty, where
    /// `ChooseHero` would leave the one chosen before.
    #[test]
    fn reset_for_pregame_0x006d0720_empties_the_choice_then_takes_the_first_hero() {
        let hero = |name: &str| HeroEntry {
            name: name.into(),
            folder: name.into(),
            ..Default::default()
        };
        let mut v = SaveView {
            hero: "Cousland".into(),
            heroes: vec![hero("Aeducan"), hero("Surana")],
            ..Default::default()
        };
        v.reset_for_pregame();
        assert_eq!(v.hero, "Aeducan");
        v.heroes.clear();
        v.reset_for_pregame();
        assert_eq!(v.hero, "", "an empty list leaves no hero chosen");
    }

    /// `StartCharGen` (0x0066B0E0, command 746): no creature of that id, nothing is asked for (`0066b1bd`).
    #[test]
    fn start_char_gen_0x0066b0e0_does_nothing_for_no_creature() {
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        let (mut w, _) = world();
        let hero = w.hero();
        call(&mut w, hero, START_CHAR_GEN, &[O(OBJECT_INVALID), I(0), I(1)]);
        assert_eq!(w.interface.start_chargen, None);
        call(&mut w, hero, START_CHAR_GEN, &[O(hero), I(0), I(1)]);
        assert_eq!(w.interface.start_chargen, Some((hero, 0)));
    }

    /// `GetBackgroundDefaultsIndex` (0x0066C500, command 637): a creature without stats (no properties) gives -1 (`0066c548`).
    #[test]
    fn background_defaults_index_0x0066c500_is_minus_one_without_stats() {
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(c)]), [I(-1)]);
    }

    /// `GetBackgroundDefaultsIndex` (0x0066C500, command 637): a creature with stats is answered by
    /// `ForScript_GetBackgroundDefaultsIndex` (CALL 0x0071BE90 at 0x0066C54C), race * 1000 + class (property 27's base)
    /// * 100 + background (property 37's base), pushed as the one int (0x0066C55A).
    #[test]
    fn background_defaults_index_0x0066c500_pushes_race_class_and_background() {
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::properties::BASE;
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        {
            let x = w.get_mut(c).unwrap();
            x.state.insert("race", 3);
            x.properties.insert((27, BASE), 2.0);
            x.properties.insert((37, BASE), 5.0);
        }
        assert_eq!(call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(c)]), [I(3_205)]);
    }

    /// `GetBackgroundDefaultsIndex` (0x0066C500): an id `GetCreatureById` (0x005D58C0) finds no creature for, a placeable
    /// even with properties or no object at all, pushes -1 (`JZ` at 0x0066C539, ESI -1 from 0x0066C50C).
    #[test]
    fn background_defaults_index_0x0066c500_is_minus_one_for_no_creature() {
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::properties::BASE;
        let (mut w, area) = world();
        let hero = w.hero();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        {
            let x = w.get_mut(p).unwrap();
            x.properties.insert((27, BASE), 2.0);
            x.properties.insert((37, BASE), 5.0);
        }
        assert_eq!(call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(p)]), [I(-1)]);
        assert_eq!(
            call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(OBJECT_INVALID)]),
            [I(-1)]
        );
    }

    /// A world with its module and its hero, a creature.
    fn end_world() -> World {
        let w = World::default();
        assert!(w.get(w.module()).is_some());
        assert!(w.get(w.hero()).is_some_and(|o| o.kind == ObjectType::Creature));
        w
    }

    fn msg(creature: u32, mode: i32, exit: i32) -> CharGenEnd {
        CharGenEnd { creature, mode, exit }
    }

    fn end_event(steps: &[End]) -> &crate::scripting::events::EventData {
        let events: Vec<&crate::scripting::events::EventData> = steps
            .iter()
            .filter_map(|s| match s {
                End::DeliverNow(e) => Some(e),
                _ => None,
            })
            .collect();
        assert_eq!(events.len(), 1, "{steps:?}");
        events[0]
    }

    /// The steps without the event's data, to compare orders.
    fn names(steps: &[End]) -> Vec<&'static str> {
        steps
            .iter()
            .map(|s| match s {
                End::SetGameModeLoading => "loading",
                End::SendOnlineTelemetry => "telemetry",
                End::DeliverNow(_) => "event",
                End::RecordStorySoFarLevelUp => "record",
                End::UpdateCharacterPortrait => "portrait",
                End::WriteHeroStatsXml => "stats",
                End::AiMasterUpdate => "drain",
                End::ClearCharGenCreature => "clear",
            })
            .collect()
    }

    /// 0x007FCAD8: with no module, the jump to 0x007FCD2B leaves the token's clear alone, whatever the mode.
    #[test]
    fn char_gen_end_without_a_module_only_clears_the_token() {
        let mut w = end_world();
        let module = w.module();
        w.destroy(module);
        let hero = w.hero();
        for mode in [0, 1] {
            for (save, paperdoll) in [(false, false), (true, true)] {
                let steps = end(&w, &msg(hero, mode, CHAR_GEN_END_HERO_EXIT), save, paperdoll);
                assert_eq!(steps, [End::ClearCharGenCreature]);
            }
        }
    }

    /// The message's +4, +8 and +0xC, each 0 where missing or not a number.
    #[test]
    fn char_gen_end_parses_creature_mode_and_exit() {
        assert_eq!(CharGenEnd::parse(&["130", "0", "2"]), msg(130, 0, 2));
        assert_eq!(CharGenEnd::parse(&["130", "1", "1"]), msg(130, 1, 1));
        assert_eq!(CharGenEnd::parse(&["130"]), msg(130, 0, 0));
        assert_eq!(CharGenEnd::parse(&["130", "x", "3"]), msg(130, 0, 3));
        assert_eq!(CharGenEnd::parse(&[]), msg(0, 0, 0));
        // The creature is a dword passed on whole (0x007FCBD4): above i32's range, and a negative one as its bits.
        assert_eq!(CharGenEnd::parse(&["4294967295", "1", "2"]), msg(u32::MAX, 1, 2));
        assert_eq!(CharGenEnd::parse(&["-2", "0", "1"]), msg((-2i32) as u32, 0, 1));
        let w = end_world();
        let steps = end(&w, &CharGenEnd::parse(&["4294967295", "1", "2"]), false, false);
        assert_eq!(end_event(&steps).objects, [u32::MAX]);
    }

    /// 0x007FCADE-0x007FCB35: creation's end (mode 0) asks for the loading mode first, and sends no telemetry, at either
    /// exit point and for the hero or not.
    #[test]
    fn char_gen_end_creation_asks_for_loading_first_and_no_telemetry() {
        let w = end_world();
        let hero = w.hero();
        for (creature, exit) in [
            (hero, CHAR_GEN_END_HERO_EXIT),
            (hero, 2),
            (hero + 1000, CHAR_GEN_END_HERO_EXIT),
        ] {
            let steps = end(&w, &msg(creature, 0, exit), false, false);
            assert_eq!(steps.first(), Some(&End::SetGameModeLoading));
            assert_eq!(steps.iter().filter(|s| **s == End::SetGameModeLoading).count(), 1);
            assert!(!steps.contains(&End::SendOnlineTelemetry));
        }
    }

    /// 0x007FCB4E-0x007FCB8E: a level-up's end sends 'GAME' 'LAUT' "0" before the event only for the hero at exit 1, and asks
    /// for no loading.
    #[test]
    fn char_gen_end_level_up_sends_telemetry_only_for_the_hero_at_exit_one() {
        assert_eq!(CHAR_GEN_END_TELEMETRY_GROUP.to_be_bytes(), *b"GAME");
        assert_eq!(CHAR_GEN_END_TELEMETRY_KIND.to_be_bytes(), *b"LAUT");
        assert_eq!(CHAR_GEN_END_TELEMETRY_VALUE, "0");
        assert_eq!(CHAR_GEN_END_HERO_EXIT, 1);
        let w = end_world();
        let hero = w.hero();
        let steps = end(&w, &msg(hero, 1, CHAR_GEN_END_HERO_EXIT), false, false);
        assert_eq!(names(&steps), ["telemetry", "event", "clear"]);
        for (creature, exit) in [(hero, 2), (hero, 0), (hero + 1000, CHAR_GEN_END_HERO_EXIT)] {
            let steps = end(&w, &msg(creature, 1, exit), false, false);
            assert_eq!(names(&steps), ["event", "clear"]);
        }
    }

    /// 0x007FCBD1-0x007FCC16: one CHARGEN_END (0x3B) from the module to the module, object 0 the message's creature, int 0 its
    /// mode and int 1 its exit point, as they are.
    #[test]
    fn char_gen_end_delivers_one_chargen_end_with_the_message() {
        assert_eq!(crate::gui::levelup::CHARGEN_END, 0x3B);
        let w = end_world();
        let module = w.module();
        for m in [msg(130, 0, 2), msg(77, 1, 1), msg(5, 3, -4)] {
            let steps = end(&w, &m, true, true);
            let e = end_event(&steps);
            assert_eq!(e.kind, crate::gui::levelup::CHARGEN_END);
            assert_eq!((e.creator, e.target), (module, module));
            assert_eq!(e.objects, [m.creature]);
            assert_eq!(e.ints, [m.mode, m.exit]);
            assert!(e.strings.is_empty());
        }
    }

    /// 0x007FCCBE: creation's end records the story so far after the event whatever the level-up flag, the creature and the
    /// exit point.
    #[test]
    fn char_gen_end_creation_records_the_story_whatever_flag_creature_or_exit() {
        let mut w = end_world();
        let hero = w.hero();
        for flagged in [false, true] {
            if flagged {
                w.interface.can_level_up.insert(hero);
            }
            for (creature, exit) in [(hero, CHAR_GEN_END_HERO_EXIT), (hero, 2), (hero + 1000, 0)] {
                let steps = end(&w, &msg(creature, 0, exit), true, false);
                assert_eq!(names(&steps), ["loading", "event", "record", "drain", "clear"]);
            }
        }
    }

    /// 0x007FCCF4-0x007FCD0D: with the creation screen's paperdoll, the record is followed by the portrait and then the
    /// stats; without, by neither.
    #[test]
    fn char_gen_end_creation_with_a_paperdoll_updates_portrait_then_stats() {
        let w = end_world();
        let hero = w.hero();
        let with = end(&w, &msg(hero, 0, 2), true, true);
        assert_eq!(
            names(&with),
            ["loading", "event", "record", "portrait", "stats", "drain", "clear"]
        );
        let without = end(&w, &msg(hero, 0, 2), true, false);
        assert_eq!(names(&without), ["loading", "event", "record", "drain", "clear"]);
    }

    /// 0x007FCC99: a level-up's end records only for the hero at exit 1 with its level-up flag clear, and never makes the
    /// portrait or the stats, paperdoll or not.
    #[test]
    fn char_gen_end_level_up_records_only_for_the_hero_at_exit_one_unflagged() {
        let mut w = end_world();
        let hero = w.hero();
        for paperdoll in [false, true] {
            let steps = end(&w, &msg(hero, 1, CHAR_GEN_END_HERO_EXIT), true, paperdoll);
            assert_eq!(names(&steps), ["telemetry", "event", "record", "clear"]);
            for (creature, exit) in [(hero, 2), (hero + 1000, CHAR_GEN_END_HERO_EXIT)] {
                let steps = end(&w, &msg(creature, 1, exit), true, paperdoll);
                assert!(!steps.contains(&End::RecordStorySoFarLevelUp), "{steps:?}");
                assert!(!steps.contains(&End::UpdateCharacterPortrait));
                assert!(!steps.contains(&End::WriteHeroStatsXml));
            }
        }
        // The flag set (+0xB84): 0x007FCCAC with a level-up's mode jumps to 0x007FCD2B.
        w.interface.can_level_up.insert(hero);
        let steps = end(&w, &msg(hero, 1, CHAR_GEN_END_HERO_EXIT), true, true);
        assert_eq!(names(&steps), ["telemetry", "event", "clear"]);
    }

    /// 0x007FCC30 and 0x007FCC61: no save-game object, or a hero that is no creature, records nothing in either mode; the
    /// drain of creation's end stays.
    #[test]
    fn char_gen_end_without_a_save_or_a_hero_records_nothing() {
        let w = end_world();
        let hero = w.hero();
        assert_eq!(
            names(&end(&w, &msg(hero, 0, 2), false, true)),
            ["loading", "event", "drain", "clear"]
        );
        assert_eq!(
            names(&end(&w, &msg(hero, 1, CHAR_GEN_END_HERO_EXIT), false, true)),
            ["telemetry", "event", "clear"]
        );
        let mut gone = end_world();
        let hero = gone.hero();
        gone.destroy(hero);
        assert_eq!(
            names(&end(&gone, &msg(hero, 0, 2), true, true)),
            ["loading", "event", "drain", "clear"]
        );
        assert_eq!(
            names(&end(&gone, &msg(hero, 1, CHAR_GEN_END_HERO_EXIT), true, true)),
            ["telemetry", "event", "clear"]
        );
    }

    /// 0x007FCD12-0x007FCD26: creation's end drains after the event and any record; a level-up's never drains.
    #[test]
    fn char_gen_end_drains_only_at_creations_end_after_the_event() {
        let w = end_world();
        let hero = w.hero();
        let steps = names(&end(&w, &msg(hero, 0, 1), true, true));
        let drain = steps.iter().position(|s| *s == "drain").expect("a drain");
        assert!(drain > steps.iter().position(|s| *s == "event").unwrap());
        assert!(drain > steps.iter().position(|s| *s == "stats").unwrap());
        assert_eq!(steps.iter().filter(|s| **s == "drain").count(), 1);
        for mode in [1, 2, -1] {
            for save in [false, true] {
                let steps = end(&w, &msg(hero, mode, CHAR_GEN_END_HERO_EXIT), save, true);
                assert!(!steps.contains(&End::AiMasterUpdate), "{steps:?}");
            }
        }
    }

    /// 0x007FCD2B-0x007FCD5B: every end clears the token, last and once.
    #[test]
    fn char_gen_end_always_clears_the_token_last() {
        let w = end_world();
        let hero = w.hero();
        for mode in [0, 1] {
            for exit in [1, 2] {
                for save in [false, true] {
                    let steps = end(&w, &msg(hero, mode, exit), save, true);
                    assert_eq!(steps.last(), Some(&End::ClearCharGenCreature));
                    assert_eq!(steps.iter().filter(|s| **s == End::ClearCharGenCreature).count(), 1);
                }
            }
        }
    }
}
