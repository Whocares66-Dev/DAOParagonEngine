//! `GUI::GUICharGenBase`: the selects, the assigns and the end of character generation.

use crate::game_modes::chargen::CHARGEN_BACKGROUND;
use crate::game_modes::chargen::CHARGEN_CLASS;
use crate::game_modes::chargen::CHARGEN_GENDER;
use crate::game_modes::chargen::CHARGEN_RACE;
use crate::game_modes::chargen::CHARGEN_SPECIALIZATION;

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
    /// The creature the screen works on (message +4): every event the message raises carries it as object 0
    /// (`SetObject(0, [msg+4])`, 0x007367D6 for the gender; 0x007368DC, 0x00736A6C, 0x00736BFA, 0x00736CFC for the rest).
    pub creature: u32,
    pub old: i32,
    pub new: i32,
    /// Rebuild the paper creature and load the head's first preset after the events.
    pub update: bool,
}

impl Select {
    /// The message's arguments (the text after its name, split at spaces).
    pub fn parse(kind: SelectKind, tokens: &[&str]) -> Self {
        let n = |i: usize| tokens.get(i).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
        // The id is a dword the handlers pass on as it is (`MOV EAX,[EBX+4]` 0x007367D6 to `SetObject` 0x007367E6, no
        // test between): one above i32's range is read whole, a negative one as its bits.
        let creature = tokens
            .first()
            .and_then(|t| t.parse::<u32>().ok())
            .unwrap_or(n(0) as u32);
        if kind == SelectKind::Specialization {
            Self {
                kind,
                creature,
                old: 0,
                new: n(1),
                update: n(2) != 0,
            }
        } else {
            Self {
                kind,
                creature,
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

    /// `HandleMessage_CharGenSelectGenderMessage` (0x00736760), and the race's, class's, specialization's and background's
    /// handlers (0x00736860, 0x007369F0, 0x00736B80, 0x00736C80), which work the same way. These are the steps the screen
    /// takes, in order. First, each of the message's events goes at once to the module (`AIMaster::DeliverNow(module,
    /// module, 10, …)`, 0x00736810), with the message's creature as object 0. Then, only where the update flag is set
    /// (0x00736815), the paper creature is rebuilt with the choice's kind (`RebuildPaperCreature` 0x007356F0, 0x0073681B).
    /// Last, if the screen has a paperdoll (+0x110, 0x0073682A), the head's first preset is loaded (`LoadHeadPreset(0.0,
    /// true, false)` 0x0080AC50, 0x00736838). Every such message is handled (0x0073683D).
    pub fn handle_message(&self, module: u32, paperdoll: bool) -> Vec<SelectStep> {
        let mut steps: Vec<SelectStep> = self
            .events()
            .into_iter()
            .map(|ints| {
                let mut e = crate::scripting::events::EventData::new(self.kind.event());
                e.creator = module;
                e.target = module;
                e.objects = vec![self.creature];
                e.ints = ints;
                SelectStep::DeliverNow(e)
            })
            .collect();
        if self.update {
            steps.push(SelectStep::RebuildPaperCreature(self.kind.paper_kind()));
            if paperdoll {
                steps.push(SelectStep::LoadHeadPreset);
            }
        }
        steps
    }
}

/// One step of a `CharGenSelect*` message's handling ([`Select::handle_message`]).
#[derive(Clone, Debug, PartialEq)]
pub enum SelectStep {
    /// The event, run at once on the module (`AIMaster::DeliverNow` 0x0064AD80).
    DeliverNow(crate::scripting::events::EventData),
    /// The paper creature made again from the hero, with this kind (`RebuildPaperCreature` 0x007356F0).
    RebuildPaperCreature(i32),
    /// The paperdoll's first head preset loaded, so the sliders go back to its values (`LoadHeadPreset` 0x0080AC50).
    LoadHeadPreset,
}

/// A `<creature> <a> <b>` message's three dwords (message +4, +8, +0xC), each 0 where it is missing or not a number. The
/// creature is read whole (one above i32's range) or as its bits (a negative one).
pub(super) fn creature_and_two(tokens: &[&str]) -> (u32, i32, i32) {
    let mut words = tokens.iter();
    let creature = words
        .next()
        .and_then(|t| {
            t.parse::<u32>()
                .ok()
                .or_else(|| t.parse::<i32>().ok().map(|n| n as u32))
        })
        .unwrap_or(0);
    let mut n = || words.next().and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
    let a = n();
    let b = n();
    (creature, a, b)
}

/// A `CharGenAssignAttribute` message as the movie sends it, `<creature> <attribute> <points>` (message +4, +8, +0xC). A
/// missing number is 0; the points are negative for a refund.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssignAttribute {
    /// The creature the screen works on (message +4), passed on as it is as the event's object 0.
    pub creature: u32,
    pub attribute: i32,
    pub points: i32,
}

impl AssignAttribute {
    /// The message's arguments (the text after its name, split at spaces).
    pub fn parse(tokens: &[&str]) -> Self {
        // The creature is a dword passed on unchanged (`MOV EAX,[EBX+4]` 0x007FCDF7 to `SetObject` 0x007FCE07).
        let (creature, attribute, points) = creature_and_two(tokens);
        Self {
            creature,
            attribute,
            points,
        }
    }

    /// `GUICharGenBase::HandleMessage_CharGenAssignAttributeMessage` (0x007FCD90): one ASSIGN_ATTRIBUTES event
    /// (`[event+0x20] = 0x32`, 0x007FCE0C) from the module to the module, object 0 the message's creature (0x007FCE07), int 0
    /// the attribute (0x007FCE1B) and int 1 the points (0x007FCE28), delivered at once (`AIMaster::DeliverNow(module, module,
    /// 10, event)` 0x007FCE3D). The message is always handled (`MOV AL,1` 0x007FCE42).
    pub fn handle_message(&self, module: u32) -> crate::scripting::events::EventData {
        let mut e = crate::scripting::events::EventData::new(crate::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES);
        e.creator = module;
        e.target = module;
        e.objects = vec![self.creature];
        e.ints = vec![self.attribute, self.points];
        e
    }
}

/// A `CharGenAssignAbility` message as the movie sends it, `<creature> <ability> <specialization>` (message +4, +8, +0xC).
/// A missing number is 0; the ability is negative where it is taken back, and int 1 is 0 for a skill, talent or spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssignAbility {
    /// The creature the screen works on (message +4), passed on as it is as the event's object 0.
    pub creature: u32,
    pub ability: i32,
    pub specialization: i32,
}

impl AssignAbility {
    /// The message's arguments (the text after its name, split at spaces).
    pub fn parse(tokens: &[&str]) -> Self {
        // The creature is a dword passed on unchanged (`MOV EAX,[EBX+4]` 0x007FCEE2 to `SetObject` 0x007FCEF2).
        let (creature, ability, specialization) = creature_and_two(tokens);
        Self {
            creature,
            ability,
            specialization,
        }
    }

    /// `GUICharGenBase::HandleMessage_CharGenAssignAbilityMessage` (0x007FCE60). With no module (`GetModule` 0x005D4FC0
    /// answers no object, `TEST EAX,EAX` 0x007FCE97, the jump at 0x007FCE99) nothing is raised and the message is not
    /// handled (`XOR AL,AL` 0x007FCF44): `None`. Else one ASSIGN_ABILITIES event (`[event+0x20] = 0x33`, 0x007FCEF7) from
    /// the module to the module, object 0 the message's creature (0x007FCEF2), int 0 the ability (0x007FCF06) and int 1
    /// the specialization flag (0x007FCF13), delivered at once (`AIMaster::DeliverNow(module, module, 10, event)`
    /// 0x007FCF28); the message is handled (`MOV AL,1` 0x007FCF2D). The app's own null test (0x007FCE8A) is left: the
    /// world is handed in, always there.
    pub fn handle_message(&self, world: &crate::world::World) -> Option<crate::scripting::events::EventData> {
        let module = world.module();
        world.get(module)?;
        let mut e = crate::scripting::events::EventData::new(crate::gui::levelup::CHARGEN_ASSIGN_ABILITIES);
        e.creator = module;
        e.target = module;
        e.objects = vec![self.creature];
        e.ints = vec![self.ability, self.specialization];
        Some(e)
    }
}

/// `CharGenEnd`'s online telemetry's first tag, 'GAME' (the immediate 0x47414D45 pushed at 0x007FCB73).
pub const CHAR_GEN_END_TELEMETRY_GROUP: u32 = 0x4741_4D45;
/// Its second tag, 'LAUT' (the immediate 0x4C415554 pushed at 0x007FCB6E).
pub const CHAR_GEN_END_TELEMETRY_KIND: u32 = 0x4C41_5554;
/// Its string, "0" (0x00AE4694, pushed at 0x007FCB59).
pub const CHAR_GEN_END_TELEMETRY_VALUE: &str = "0";
/// The exit point (message +0xC) the hero's own end is told by: 1 (`CMP [EBP+0xC],0x1` at 0x007FCB53 and 0x007FCC8D).
pub const CHAR_GEN_END_HERO_EXIT: i32 = 1;

/// A `CharGenEnd` message as the movie sends it, `<creature> <mode> <exit point>` (message +4, +8, +0xC): the creature the
/// screen made or levelled up, the mode (0 creation, 1 the level-up) and the movie's exit point. A missing number is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharGenEnd {
    /// Message +4, passed on as it is as the event's object 0 (`MOV EAX,[EBP+0x4]` 0x007FCBD4 to `SetObject` 0x007FCBE0).
    pub creature: u32,
    /// Message +8: 0 for creation's end, which loads and drains; any other the level-up's.
    pub mode: i32,
    /// Message +0xC, the movie's exit point.
    pub exit: i32,
}

impl CharGenEnd {
    /// The message's arguments (the text after its name, split at spaces).
    pub fn parse(tokens: &[&str]) -> Self {
        let (creature, mode, exit) = creature_and_two(tokens);
        Self { creature, mode, exit }
    }
}

/// One step of [`handle_message_char_gen_end_message`], in order.
#[derive(Clone, Debug, PartialEq)]
pub enum CharGenEndStep {
    /// The loading mode asked for, forced, with an area transition's loading data (`SetGameMode(9, 1, data)` at 0x007FCB35,
    /// the data `GameModeLoadingData_transition(7, ...)` 0x006C5640 at 0x007FCB1D): [`GameMode::Loading`](crate::gui::GameMode)
    /// and [`LoadKind::AreaTransition`](crate::interface::mode_effects::LoadKind).
    SetGameModeLoading,
    /// The online telemetry ([`CHAR_GEN_END_TELEMETRY_GROUP`], [`CHAR_GEN_END_TELEMETRY_KIND`],
    /// [`CHAR_GEN_END_TELEMETRY_VALUE`]; `ForScript_SendOnlineTelemetry` 0x0047D4D0 at 0x007FCB8E).
    SendOnlineTelemetry,
    /// The CHARGEN_END event, run at once on the module (`AIMaster::DeliverNow` 0x0064AD80 at 0x007FCC16).
    DeliverNow(crate::scripting::events::EventData),
    /// The story so far recorded (`SaveGame::RecordStorySoFarLevelUp` 0x00646740, at 0x007FCCA5 or 0x007FCCBE).
    RecordStorySoFarLevelUp,
    /// The creation screen's paperdoll's portrait made again (`GUIPaperdoll::UpdateCharacterPortrait` 0x007B2AF0 at 0x007FCD02).
    UpdateCharacterPortrait,
    /// Then the hero's stats written (`WriteHeroStatsXml` 0x007B8ED0 at 0x007FCD0D).
    WriteHeroStatsXml,
    /// The events due drained, unbudgeted (`AIMaster::Update(0)` 0x0064AF00 at 0x007FCD26, [`crate::vm::events::dispatch`]).
    AiMasterUpdate,
    /// The `CharGenCreature` token cleared (`TokenManager::ClearObject` 0x005C6710 at 0x007FCD5B).
    ClearCharGenCreature,
}

/// `GUI::GUICharGenBase::HandleMessage_AutoLevelUpMessage` (0x007FCF60): a creature's auto level-up, which
/// `GameModeExplore::AutoLevelUpParty` (0x0070D760) sends each member it finds. CHARGEN_AUTOLEVEL
/// ([`crate::gui::levelup::CHARGEN_AUTOLEVEL`], 0x007FCFDE) from the module to the module (the module's object, `GetModule` 0x005D4FC0 at
/// 0x007FCF89, its id from +4 at 0x007FCF91), object 0 the message's creature (its +4, `SetObject(0, ..)` 0x007FCFB4), no ints
/// and no strings, is delivered at once (`DeliverNow(module, module, 10, event)`, 0x0064AD80 at 0x007FCFF3); the handler
/// answers handled (1).
///
/// Left to Rust's values: the event's allocation (0x50 bytes, `operator new` 0x00413660 at 0x007FCF9A) and its null test.
pub fn handle_message_auto_level_up_message(module: u32, creature: u32) -> crate::scripting::events::EventData {
    let mut e = crate::scripting::events::EventData::new(crate::gui::levelup::CHARGEN_AUTOLEVEL);
    e.creator = module;
    e.target = module;
    e.objects = vec![creature];
    e
}

/// `GUI::GUICharGenBase::HandleMessage_CharGenEndMessage` (0x007FCA90): the end of creation (mode 0) or of a level-up (any
/// other mode). With no module (`GetModule` 0x005D4FC0, the jump at 0x007FCAD8) only the `CharGenCreature` token is cleared.
/// Else, in order:
/// - creation's end asks for the loading mode (0x007FCADE to 0x007FCB35); a level-up's, for the hero (the party's,
///   `CCParty::GetHero` 0x0062F390) ended at exit point 1 (0x007FCB4E, 0x007FCB53), sends the online telemetry;
/// - CHARGEN_END ([`crate::gui::levelup::CHARGEN_END`], `[event+0x20] = 0x3B` at 0x007FCBE5) from the module to the module (event +0x24,
///   0x007FCBD1), object 0 the message's creature, int 0 its mode (0x007FCBF4) and int 1 its exit point (0x007FCC01), is
///   delivered at once (`DeliverNow(module, module, 10, event)`);
/// - where the app has its save-game object (`save_game`, app +0x14C, 0x007FCC29) and the party's hero is a creature
///   (`GetCreatureById` 0x005D58C0, 0x007FCC5F): creation's end records the story so far and, where the creation screen has
///   its paperdoll (`paperdoll`: the GUI manager's screen 1 a `GUICharGen`, its +0x110, 0x007FCCF4 and 0x007FCCFE), makes its
///   portrait again and writes the hero's stats; a level-up's records the story so far only where the hero ended it at exit
///   point 1 and its level-up flag (+0xB84's byte +0xC, `GetByte_0xC` 0x00838210 at 0x007FCC6D) is clear;
/// - creation's end drains the events due (0x007FCD12);
/// - the `CharGenCreature` token is cleared (0x007FCD2B on).
pub fn handle_message_char_gen_end_message(
    world: &crate::world::World,
    message: &CharGenEnd,
    save_game: bool,
    paperdoll: bool,
) -> Vec<CharGenEndStep> {
    let mut steps = Vec::new();
    let module = world.module();
    if world.get(module).is_some() {
        let creation = message.mode == 0;
        let hero = world.hero();
        let heros_end = message.creature == hero && message.exit == CHAR_GEN_END_HERO_EXIT;
        if creation {
            steps.push(CharGenEndStep::SetGameModeLoading);
        } else if heros_end {
            steps.push(CharGenEndStep::SendOnlineTelemetry);
        }
        let mut e = crate::scripting::events::EventData::new(crate::gui::levelup::CHARGEN_END);
        e.creator = module;
        e.target = module;
        e.objects = vec![message.creature];
        e.ints = vec![message.mode, message.exit];
        steps.push(CharGenEndStep::DeliverNow(e));
        let hero_creature = world
            .get(hero)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
        if save_game && hero_creature {
            if creation {
                // 0x007FCCB2: with the flag clear and the hero's own end (0x007FCC97 taken) or not (0x007FCCAC's mode 0).
                steps.push(CharGenEndStep::RecordStorySoFarLevelUp);
                if paperdoll {
                    steps.push(CharGenEndStep::UpdateCharacterPortrait);
                    steps.push(CharGenEndStep::WriteHeroStatsXml);
                }
            } else if heros_end && !world.interface.can_level_up.contains(&hero) {
                // 0x007FCC99: then to 0x007FCD12, whose drain a level-up's mode skips.
                steps.push(CharGenEndStep::RecordStorySoFarLevelUp);
            }
        }
        if creation {
            steps.push(CharGenEndStep::AiMasterUpdate);
        }
    }
    steps.push(CharGenEndStep::ClearCharGenCreature);
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_modes::chargen::CHARGEN_VOICE;
    use crate::game_modes::chargen::cc_player::IMPORT_HERO;
    use crate::game_modes::chargen::cc_player::create_hero_from_chargen;
    use crate::game_modes::chargen::cc_player::reset_for_char_gen;
    use crate::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep;
    use crate::game_modes::chargen::gui_char_gen::SelectAppearanceAndSoundSet;
    use crate::game_modes::chargen::gui_char_gen::SelectNameStep;
    use crate::game_modes::chargen::gui_char_gen::handle_message_char_gen_select_appearance_and_sound_set;
    use crate::game_modes::chargen::gui_char_gen::handle_message_char_gen_select_name_message;
    use crate::game_modes::chargen::gui_level_up::level_up_handle_message_char_gen_select_levelup_class_message;
    use crate::game_modes::chargen::gui_level_up::level_up_handle_message_char_gen_start_message;
    use crate::game_modes::chargen::gui_paperdoll::CharData;
    use crate::game_modes::chargen::gui_paperdoll::handle_message_update_paper_doll_from_seeded_character;
    use crate::game_modes::chargen::tests_support::ENTER_EVENT;
    use crate::game_modes::chargen::tests_support::saved;
    use crate::game_modes::chargen::tests_support::seeded_file;
    use crate::game_modes::chargen::tests_support::voice_event;

    /// 0x00733D10 and 0x00733DD0: the level-up screen's start and specialization, each one event on the module for the
    /// message's creature, int 0 the message's +8 as it is.
    #[test]
    fn the_level_up_screens_start_and_class_are_one_event_each() {
        let start = level_up_handle_message_char_gen_start_message(7, 42, 1);
        assert_eq!((start.kind, start.creator, start.target), (0x2C, 7, 7));
        assert_eq!((start.objects.as_slice(), start.ints.as_slice()), (&[42][..], &[1][..]));
        let class = level_up_handle_message_char_gen_select_levelup_class_message(7, 42, 3);
        assert_eq!(
            (class.kind, class.objects.as_slice(), class.ints.as_slice()),
            (0x34, &[42][..], &[3][..])
        );
    }

    /// 0x00736F2F: with no module the event goes from and to OBJECT_INVALID.
    #[test]
    fn with_no_module_the_name_event_is_on_object_invalid() {
        let mut w = crate::world::World::default();
        let module = w.module();
        w.destroy(module);
        let steps = handle_message_char_gen_select_name_message(&w, 42, "Ana");
        let SelectNameStep::DeliverNow(e) = &steps[0] else {
            panic!("{steps:?}")
        };
        assert_eq!(
            (e.creator, e.target),
            (
                crate::scripting::value::OBJECT_INVALID,
                crate::scripting::value::OBJECT_INVALID
            )
        );
    }

    /// 0x007FCF60: an auto level-up is CHARGEN_AUTOLEVEL (56, 0x007FCFDE) from the module to the module, the creature its
    /// one object (0x007FCFB4), nothing else in it.
    #[test]
    fn an_auto_level_up_is_the_chargen_autolevel_event_on_the_module_for_the_creature() {
        let e = handle_message_auto_level_up_message(7, 42);
        assert_eq!(e.kind, 56);
        assert_eq!(e.kind, crate::gui::levelup::CHARGEN_AUTOLEVEL);
        assert_eq!((e.creator, e.target), (7, 7));
        assert_eq!(e.objects, [42]);
        assert!(e.ints.is_empty() && e.strings.is_empty() && e.floats.is_empty());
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
        let selects = seeded.seeded_selects(1);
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

    /// GUICharGen registers its gender handler (0x00736760) for `CharGenSelectGenderMessage`
    /// (`RegisterHandler_CharGenSelectGenderMessage` 0x007379C0): the message reaches the gender's choice, which raises
    /// the gender's event with the new value.
    #[test]
    fn the_gender_message_reaches_the_gender_handler() {
        assert_eq!(SelectKind::from_name("CharGenSelectGender"), Some(SelectKind::Gender));
        let select = Select::parse(SelectKind::Gender, &["1", "1", "2", "0"]);
        assert_eq!(select.kind.event(), CHARGEN_GENDER);
        assert_eq!(select.new, 2);
        assert_eq!(select.events(), vec![vec![2]]);
    }

    /// GUICharGen registers its race handler (0x00736860) for `CharGenSelectRaceMessage`
    /// (`RegisterHandler_CharGenSelectRaceMessage` 0x00737A70): the message reaches the race's choice, which raises the
    /// race's event for the old race (unselected) and then for the new one (selected).
    #[test]
    fn the_race_message_reaches_the_race_handler() {
        assert_eq!(SelectKind::from_name("CharGenSelectRace"), Some(SelectKind::Race));
        let select = Select::parse(SelectKind::Race, &["1", "1", "2", "0"]);
        assert_eq!(select.kind.event(), CHARGEN_RACE);
        assert_eq!(select.new, 2);
        assert_eq!(select.events(), vec![vec![1, 0], vec![2, 1]]);
    }

    /// GUICharGen registers its class handler (0x007369F0) for `CharGenSelectClassMessage`
    /// (`RegisterHandler_CharGenSelectClassMessage` 0x00737B20): the message reaches the class's choice, which raises the
    /// class's event for the old class (unselected) and then for the new one (selected).
    #[test]
    fn the_class_message_reaches_the_class_handler() {
        assert_eq!(SelectKind::from_name("CharGenSelectClass"), Some(SelectKind::Class));
        let select = Select::parse(SelectKind::Class, &["1", "1", "2", "0"]);
        assert_eq!(select.kind.event(), CHARGEN_CLASS);
        assert_eq!(select.new, 2);
        assert_eq!(select.events(), vec![vec![1, 0], vec![2, 1]]);
    }

    /// GUICharGen registers its specialization handler (0x00736B80) for `CharGenSelectSpecializationMessage`
    /// (`RegisterHandler_CharGenSelectSpecializationMessage` 0x00737BD0): the message `<creature> <specialization> <update>`
    /// reaches the specialization's choice, which raises the specialization's event once, with the specialization alone,
    /// and raises nothing for specialization 0.
    #[test]
    fn the_specialization_message_reaches_the_specialization_handler() {
        assert_eq!(
            SelectKind::from_name("CharGenSelectSpecialization"),
            Some(SelectKind::Specialization)
        );
        let select = Select::parse(SelectKind::Specialization, &["1", "3", "0"]);
        assert_eq!(select.kind.event(), CHARGEN_SPECIALIZATION);
        assert_eq!(select.new, 3);
        assert!(!select.update);
        assert_eq!(select.events(), vec![vec![3]]);
        assert!(
            Select::parse(SelectKind::Specialization, &["1", "0", "0"])
                .events()
                .is_empty()
        );
    }

    /// GUICharGen registers its background handler (0x00736C80) for `CharGenSelectBackgroundMessage`
    /// (`RegisterHandler_CharGenSelectBackgroundMessage` 0x00737C80): the message `<creature> <old> <new> <update>` reaches
    /// the background's choice, which raises the background's event (0x37) for the old background (int 1 = 0) when it is
    /// nonzero, then for the new one (int 1 = 1) when it is nonzero, and with the update flag rebuilds the paper creature
    /// as kind 3.
    #[test]
    fn the_background_message_reaches_the_background_handler() {
        assert_eq!(
            SelectKind::from_name("CharGenSelectBackground"),
            Some(SelectKind::Background)
        );
        let select = Select::parse(SelectKind::Background, &["1", "2", "3", "1"]);
        assert_eq!(select.kind.event(), CHARGEN_BACKGROUND);
        assert_eq!(select.kind.paper_kind(), 3);
        assert_eq!(select.old, 2);
        assert_eq!(select.new, 3);
        assert!(select.update);
        assert_eq!(select.events(), vec![vec![2, 0], vec![3, 1]]);
        assert_eq!(
            Select::parse(SelectKind::Background, &["1", "0", "3", "0"]).events(),
            vec![vec![3, 1]]
        );
        assert_eq!(
            Select::parse(SelectKind::Background, &["1", "2", "0", "0"]).events(),
            vec![vec![2, 0]]
        );
    }

    /// `HandleMessage_CharGenSelectGenderMessage` (0x00736760): every gender message raises exactly one event,
    /// CHARGEN_GENDER (0x36, stored at 0x007367EB), whatever its values. A gender of 0 still raises it, because nothing is
    /// checked before `DeliverNow` (0x00736810).
    #[test]
    fn a_gender_message_always_raises_one_gender_event() {
        assert_eq!(CHARGEN_GENDER, 0x36);
        assert_eq!(SelectKind::Gender.event(), CHARGEN_GENDER);
        assert_eq!(
            Select::parse(SelectKind::Gender, &["5", "0", "0", "0"]).events(),
            vec![vec![0]]
        );
        assert_eq!(Select::parse(SelectKind::Gender, &[]).events(), vec![vec![0]]);
    }

    /// 0x00736760: the event's object 0 is the creature the message names, the dword at message +4 passed on unchanged
    /// (`MOV EAX,[EBX+4]` 0x007367D6 to `SetObject(0, …)` 0x007367E6, no test between): an id above i32's range is whole,
    /// one written as a negative number is its bits. The seeded character's messages name the paperdoll's creature
    /// (0x007BB3A0).
    #[test]
    fn the_gender_event_is_for_the_messages_creature() {
        let object = |first: &str| {
            let steps = Select::parse(SelectKind::Gender, &[first, "1", "2", "0"]).handle_message(9, true);
            match &steps[0] {
                SelectStep::DeliverNow(e) => e.objects.clone(),
                other => panic!("the first step is the event, not {other:?}"),
            }
        };
        assert_eq!(object("130"), vec![130]);
        assert_eq!(object("7"), vec![7]);
        assert_eq!(object("4294967295"), vec![u32::MAX]);
        assert_eq!(object("-1"), vec![u32::MAX]);
        assert_eq!(object("-2"), vec![u32::MAX - 1]);
        let seeded = CharData {
            gender: 2,
            ..CharData::default()
        };
        assert!(seeded.seeded_selects(130).iter().all(|s| s.creature == 130));
    }

    /// 0x00736760: the event's only int is the new gender (message +0xC, `SetInteger(0, …)` at 0x007367F2). The old one
    /// (+8) is never read, so there is no event that unselects it, unlike the race's.
    #[test]
    fn only_the_new_gender_is_raised() {
        assert_eq!(
            Select::parse(SelectKind::Gender, &["130", "2", "1", "0"]).events(),
            vec![vec![1]]
        );
        assert_eq!(
            Select::parse(SelectKind::Gender, &["130", "1", "1", "0"]).events(),
            vec![vec![1]]
        );
        assert_eq!(
            Select::parse(SelectKind::Race, &["130", "2", "1", "0"]).events(),
            vec![vec![2, 0], vec![1, 1]]
        );
    }

    /// 0x00736760: only a nonzero update flag (message +0x10, 0x00736815) asks for the paper creature to be rebuilt for a
    /// gender change (`RebuildPaperCreature(0)`, 0x0073681B) and the head's first preset loaded (0x00736838). With 0,
    /// neither happens.
    #[test]
    fn only_the_update_flag_rebuilds_the_paper_creature_for_a_gender() {
        assert_eq!(SelectKind::Gender.paper_kind(), 0);
        for set in ["1", "2", "-1"] {
            let steps = Select::parse(SelectKind::Gender, &["130", "1", "2", set]).handle_message(9, true);
            assert!(steps.contains(&SelectStep::RebuildPaperCreature(0)), "flag {set}");
            assert!(steps.contains(&SelectStep::LoadHeadPreset), "flag {set}");
        }
        for tokens in [&["130", "1", "2", "0"][..], &["130", "1", "2"][..]] {
            let steps = Select::parse(SelectKind::Gender, tokens).handle_message(9, true);
            assert_eq!(steps.len(), 1, "the event alone");
            assert!(matches!(&steps[0], SelectStep::DeliverNow(e) if e.kind == CHARGEN_GENDER));
        }
    }

    /// 0x00736760: the gender's event goes at once to the module, with the module as creator and target
    /// (`DeliverNow(module, module, 10, …)` at 0x00736810), object 0 the message's creature and int 0 the new gender.
    #[test]
    fn the_gender_event_is_delivered_on_the_module() {
        let steps = Select::parse(SelectKind::Gender, &["130", "1", "2", "0"]).handle_message(9, true);
        let mut want = crate::scripting::events::EventData::new(CHARGEN_GENDER);
        want.creator = 9;
        want.target = 9;
        want.objects = vec![130];
        want.ints = vec![2];
        assert_eq!(steps, vec![SelectStep::DeliverNow(want)]);
    }

    /// 0x007FCD90: the event is from the module to the module (`DeliverNow(module, module, 10, …)`, 0x007FCE3D).
    #[test]
    fn an_attribute_assignment_goes_from_the_module_to_the_module() {
        let e = AssignAttribute::parse(&["130", "1", "3"]).handle_message(9);
        assert_eq!((e.creator, e.target), (9, 9));
    }

    /// 0x007FCD90: object 0 is the message's creature (+4, 0x007FCDF7 to `SetObject(0)` 0x007FCE07), not the hero, and
    /// an id above i32's range or a negative one is passed on as its bits.
    #[test]
    fn an_attribute_assignment_is_for_the_messages_creature() {
        let e = AssignAttribute::parse(&["130", "1", "3"]).handle_message(9);
        assert_eq!(e.objects, vec![130]);
        let big = AssignAttribute::parse(&["4294967295", "1", "3"]).handle_message(9);
        assert_eq!(big.objects, vec![u32::MAX]);
        let negative = AssignAttribute::parse(&["-2", "1", "3"]).handle_message(9);
        assert_eq!(negative.objects, vec![(-2i32) as u32]);
    }

    /// 0x007FCD90: int 0 is the attribute (+8, 0x007FCE1B) and int 1 the points (+0xC, 0x007FCE28), as given: a refund's
    /// negative points and zero points are passed on unchecked.
    #[test]
    fn an_attribute_assignment_carries_the_attribute_then_the_points() {
        let e = AssignAttribute::parse(&["130", "4", "2"]).handle_message(9);
        assert_eq!(e.ints, vec![4, 2]);
        let refund = AssignAttribute::parse(&["130", "4", "-1"]).handle_message(9);
        assert_eq!(refund.ints, vec![4, -1]);
        let zero = AssignAttribute::parse(&["130", "4", "0"]).handle_message(9);
        assert_eq!(zero.ints, vec![4, 0]);
    }

    /// 0x007FCD90: the event carries one object (0x007FCE07) and no strings: nothing else is set on it.
    #[test]
    fn an_attribute_assignment_carries_one_object_and_no_strings() {
        let e = AssignAttribute::parse(&["130", "4", "2"]).handle_message(9);
        assert_eq!(e.objects.len(), 1);
        assert!(e.strings.is_empty());
        let mut want = crate::scripting::events::EventData::new(crate::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES);
        want.creator = 9;
        want.target = 9;
        want.objects = vec![130];
        want.ints = vec![4, 2];
        assert_eq!(e, want);
    }

    /// 0x007FCD90: every message is handled (`MOV AL,1` 0x007FCE42, no branch on its contents): even one missing its
    /// numbers still raises its event, the missing ones 0.
    #[test]
    fn every_attribute_assignment_raises_its_event() {
        let e = AssignAttribute::parse(&[]).handle_message(9);
        assert_eq!(e.kind, crate::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES);
        assert_eq!(e.objects, vec![0]);
        assert_eq!(e.ints, vec![0, 0]);
        let partial = AssignAttribute::parse(&["130", "x"]).handle_message(9);
        assert_eq!(partial.ints, vec![0, 0]);
    }

    /// 0x007FCE60: with no module (0x007FCE8C, 0x007FCE99) nothing is raised and the message is not handled
    /// (`XOR AL,AL` 0x007FCF44).
    #[test]
    fn an_ability_assignment_without_a_module_raises_nothing() {
        let mut w = crate::world::World::default();
        let module = w.module();
        w.destroy(module);
        let assign = AssignAbility::parse(&["130", "5", "0"]);
        assert_eq!(assign.handle_message(&w), None);
    }

    /// 0x00736E10: one SELECT_SOUNDSET event (`[event+0x20] = 0x30` at 0x00736EA3), delivered first (0x00736EC0),
    /// paperdoll or not, and only one.
    #[test]
    fn the_voice_choice_delivers_one_select_soundset_first() {
        let w = crate::world::World::default();
        let m = SelectAppearanceAndSoundSet::parse(&["130", "0", "pc_f_a"]);
        for paperdoll in [false, true] {
            let steps = handle_message_char_gen_select_appearance_and_sound_set(&w, &m, paperdoll);
            assert_eq!(voice_event(&steps).kind, CHARGEN_VOICE);
            assert_eq!(CHARGEN_VOICE, 0x30);
            let events = steps
                .iter()
                .filter(|s| matches!(s, AppearanceAndSoundSetStep::DeliverNow(_)))
                .count();
            assert_eq!(events, 1);
        }
    }

    /// 0x007FCE60: the event is from the module to the module (`DeliverNow(module, module, 10, …)`, 0x007FCF28).
    #[test]
    fn an_ability_assignment_goes_from_the_module_to_the_module() {
        let w = crate::world::World::default();
        let e = AssignAbility::parse(&["130", "5", "0"]).handle_message(&w).unwrap();
        assert_eq!((e.creator, e.target), (w.module(), w.module()));
    }

    /// 0x007FCE60: object 0 is the message's creature (+4, 0x007FCEE2 to `SetObject(0)` 0x007FCEF2), not the hero, and
    /// an id above i32's range or a negative one is passed on as its bits.
    #[test]
    fn an_ability_assignment_is_for_the_messages_creature() {
        let w = crate::world::World::default();
        let e = AssignAbility::parse(&["130", "5", "0"]).handle_message(&w).unwrap();
        assert_eq!(e.objects, vec![130]);
        let big = AssignAbility::parse(&["4294967295", "5", "0"])
            .handle_message(&w)
            .unwrap();
        assert_eq!(big.objects, vec![u32::MAX]);
        let negative = AssignAbility::parse(&["-2", "5", "0"]).handle_message(&w).unwrap();
        assert_eq!(negative.objects, vec![(-2i32) as u32]);
    }

    /// 0x007FCE60: int 0 is the ability (+8, 0x007FCF06) and int 1 the specialization flag (+0xC, 0x007FCF13), as given:
    /// a negative ability (taken back) and a zero one are passed on unchecked.
    #[test]
    fn an_ability_assignment_carries_the_ability_then_the_flag() {
        let w = crate::world::World::default();
        let e = AssignAbility::parse(&["130", "5", "1"]).handle_message(&w).unwrap();
        assert_eq!(e.ints, vec![5, 1]);
        let back = AssignAbility::parse(&["130", "-5", "0"]).handle_message(&w).unwrap();
        assert_eq!(back.ints, vec![-5, 0]);
        let zero = AssignAbility::parse(&["130", "0", "0"]).handle_message(&w).unwrap();
        assert_eq!(zero.ints, vec![0, 0]);
    }

    /// 0x007FCE60: the event carries one object (0x007FCEF2) and no strings: nothing else is set on it.
    #[test]
    fn an_ability_assignment_carries_one_object_and_no_strings() {
        let w = crate::world::World::default();
        let e = AssignAbility::parse(&["130", "5", "1"]).handle_message(&w).unwrap();
        assert!(e.strings.is_empty());
        let mut want = crate::scripting::events::EventData::new(crate::gui::levelup::CHARGEN_ASSIGN_ABILITIES);
        want.creator = w.module();
        want.target = w.module();
        want.objects = vec![130];
        want.ints = vec![5, 1];
        assert_eq!(e, want);
    }

    /// 0x007FCE60: with a module every message is handled (`MOV AL,1` 0x007FCF2D, no branch on its contents): even one
    /// missing its numbers raises its event, the missing ones 0.
    #[test]
    fn every_ability_assignment_with_a_module_raises_its_event() {
        let w = crate::world::World::default();
        let e = AssignAbility::parse(&[]).handle_message(&w).unwrap();
        assert_eq!(e.kind, crate::gui::levelup::CHARGEN_ASSIGN_ABILITIES);
        assert_eq!(e.objects, vec![0]);
        assert_eq!(e.ints, vec![0, 0]);
        let partial = AssignAbility::parse(&["130", "x"]).handle_message(&w).unwrap();
        assert_eq!(partial.ints, vec![0, 0]);
    }

    /// 0x00736760: with the update flag set, the event is delivered first (0x00736810), then the paper creature is
    /// rebuilt for a gender (kind 0, 0x0073681B), then the head's first preset is loaded (0x00736838).
    #[test]
    fn the_gender_event_comes_before_the_rebuild_and_the_preset() {
        let steps = Select::parse(SelectKind::Gender, &["130", "1", "2", "1"]).handle_message(9, true);
        assert_eq!(steps.len(), 3);
        assert!(matches!(&steps[0], SelectStep::DeliverNow(e) if e.kind == CHARGEN_GENDER && e.ints == [2]));
        assert_eq!(steps[1], SelectStep::RebuildPaperCreature(0));
        assert_eq!(steps[2], SelectStep::LoadHeadPreset);
    }

    /// 0x00736760: with no paperdoll (+0x110 null, 0x0073682A) the preset is not loaded, but the event and the rebuild
    /// still happen.
    #[test]
    fn no_paperdoll_loads_no_preset() {
        let steps = Select::parse(SelectKind::Gender, &["130", "1", "2", "1"]).handle_message(9, false);
        assert_eq!(steps.len(), 2);
        assert!(matches!(&steps[0], SelectStep::DeliverNow(_)));
        assert_eq!(steps[1], SelectStep::RebuildPaperCreature(0));
        let steps = Select::parse(SelectKind::Gender, &["130", "1", "2", "0"]).handle_message(9, true);
        assert!(!steps.contains(&SelectStep::LoadHeadPreset));
    }

    /// 0x00736760: every gender message is handled (AL = 1 at 0x0073683D). Its name is always a select, whatever words
    /// follow, and always delivers its event.
    #[test]
    fn every_gender_message_is_handled() {
        assert_eq!(SelectKind::from_name("CharGenSelectGender"), Some(SelectKind::Gender));
        for tokens in [&[][..], &["x"][..], &["130", "1", "2", "1"][..]] {
            let steps = Select::parse(SelectKind::Gender, tokens).handle_message(9, true);
            assert!(matches!(steps.first(), Some(SelectStep::DeliverNow(_))));
        }
    }

    /// The events a select message's steps deliver, in order.
    fn delivered(steps: &[SelectStep]) -> Vec<&crate::scripting::events::EventData> {
        steps
            .iter()
            .filter_map(|s| match s {
                SelectStep::DeliverNow(e) => Some(e),
                _ => None,
            })
            .collect()
    }

    /// `HandleMessage_CharGenSelectRaceMessage` (0x00736860): a nonzero old race raises CHARGEN_RACE (0x2E, 0x007368F1)
    /// with int 0 the old race and int 1 = 0, unselected (0x00736905).
    #[test]
    fn an_old_race_is_raised_as_unselected() {
        assert_eq!(CHARGEN_RACE, 0x2E);
        let steps = Select::parse(SelectKind::Race, &["130", "3", "0", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, CHARGEN_RACE);
        assert_eq!(events[0].ints, [3, 0]);
    }

    /// 0x00736860: a nonzero new race raises CHARGEN_RACE (0x0073696B) with int 0 the new race and int 1 = 1, selected
    /// (0x0073697F).
    #[test]
    fn a_new_race_is_raised_as_selected() {
        let steps = Select::parse(SelectKind::Race, &["130", "0", "4", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, CHARGEN_RACE);
        assert_eq!(events[0].ints, [4, 1]);
    }

    /// 0x00736860: a zero old race raises no unselect event, and a zero new race no select event (0x007368B8, 0x0073692A).
    /// Both zero, no event at all.
    #[test]
    fn a_zero_race_raises_nothing_for_it() {
        assert!(
            Select::parse(SelectKind::Race, &["130", "0", "0", "0"])
                .handle_message(9, true)
                .is_empty()
        );
        assert!(
            Select::parse(SelectKind::Race, &["130", "0", "0", "1"])
                .handle_message(9, true)
                .iter()
                .all(|s| !matches!(s, SelectStep::DeliverNow(_)))
        );
    }

    /// 0x00736860: the old race's unselect comes before the new race's select (0x00736921, then 0x0073699B), and the same
    /// race as old and new still raises both.
    #[test]
    fn the_old_race_is_unselected_before_the_new_is_selected() {
        let steps = Select::parse(SelectKind::Race, &["130", "3", "4", "0"]).handle_message(9, true);
        let ints: Vec<_> = delivered(&steps).iter().map(|e| e.ints.clone()).collect();
        assert_eq!(ints, vec![vec![3, 0], vec![4, 1]]);
        let steps = Select::parse(SelectKind::Race, &["130", "4", "4", "0"]).handle_message(9, true);
        let ints: Vec<_> = delivered(&steps).iter().map(|e| e.ints.clone()).collect();
        assert_eq!(ints, vec![vec![4, 0], vec![4, 1]]);
    }

    /// 0x00736860: each race event's object 0 is the message's creature (+4, 0x007368DC and 0x00736956).
    #[test]
    fn both_race_events_are_for_the_messages_creature() {
        let steps = Select::parse(SelectKind::Race, &["130", "3", "4", "0"]).handle_message(9, true);
        assert!(delivered(&steps).iter().all(|e| e.objects == [130]));
    }

    /// 0x00736860: each race event goes at once to the module, as its creator and target (`DeliverNow(module, module, 10,
    /// …)` at 0x00736921 and 0x0073699B).
    #[test]
    fn both_race_events_are_delivered_on_the_module() {
        let steps = Select::parse(SelectKind::Race, &["130", "3", "4", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|e| e.creator == 9 && e.target == 9));
    }

    /// 0x00736860: only a nonzero update flag (0x007369A0), after both events, rebuilds the paper creature for a race
    /// (kind 1, 0x007369AA) and then loads the head's first preset if there is a paperdoll (0x007369BB, 0x007369C7).
    #[test]
    fn the_race_update_rebuilds_after_the_events() {
        assert_eq!(SelectKind::Race.paper_kind(), 1);
        let steps = Select::parse(SelectKind::Race, &["130", "3", "4", "1"]).handle_message(9, true);
        assert_eq!(steps.len(), 4);
        assert!(matches!(&steps[0], SelectStep::DeliverNow(_)));
        assert!(matches!(&steps[1], SelectStep::DeliverNow(_)));
        assert_eq!(steps[2], SelectStep::RebuildPaperCreature(1));
        assert_eq!(steps[3], SelectStep::LoadHeadPreset);
        let steps = Select::parse(SelectKind::Race, &["130", "3", "4", "1"]).handle_message(9, false);
        assert_eq!(steps.last(), Some(&SelectStep::RebuildPaperCreature(1)));
        let steps = Select::parse(SelectKind::Race, &["130", "3", "4", "0"]).handle_message(9, true);
        assert!(steps.iter().all(|s| matches!(s, SelectStep::DeliverNow(_))));
    }

    /// 0x00736860: every race message is handled (AL = 1 at 0x007369CC), even one that raises nothing: its name is always
    /// a select, and its handling never fails.
    #[test]
    fn every_race_message_is_handled() {
        assert_eq!(SelectKind::from_name("CharGenSelectRace"), Some(SelectKind::Race));
        for tokens in [&[][..], &["x"][..], &["130", "0", "0", "0"][..]] {
            let s = Select::parse(SelectKind::Race, tokens);
            assert_eq!(s.kind, SelectKind::Race);
            assert!(delivered(&s.handle_message(9, true)).is_empty());
        }
    }

    /// `HandleMessage_CharGenSelectClassMessage` (0x007369F0): a nonzero old class raises CHARGEN_CLASS (0x2F, 0x00736A81)
    /// with int 0 the old class and int 1 = 0, unselected (0x00736A95).
    #[test]
    fn an_old_class_is_raised_as_unselected() {
        assert_eq!(CHARGEN_CLASS, 0x2F);
        let steps = Select::parse(SelectKind::Class, &["130", "2", "0", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, CHARGEN_CLASS);
        assert_eq!(events[0].ints, [2, 0]);
    }

    /// 0x007369F0: a nonzero new class raises CHARGEN_CLASS (0x00736AFB) with int 0 the new class and int 1 = 1, selected
    /// (0x00736B0F).
    #[test]
    fn a_new_class_is_raised_as_selected() {
        let steps = Select::parse(SelectKind::Class, &["130", "0", "3", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, CHARGEN_CLASS);
        assert_eq!(events[0].ints, [3, 1]);
    }

    /// 0x007369F0: a zero old class raises no unselect event, and a zero new class no select event (0x00736A48,
    /// 0x00736ABA). Both zero, no event at all.
    #[test]
    fn a_zero_class_raises_nothing_for_it() {
        assert!(
            Select::parse(SelectKind::Class, &["130", "0", "0", "0"])
                .handle_message(9, true)
                .is_empty()
        );
        assert!(
            delivered(&Select::parse(SelectKind::Class, &["130", "0", "0", "1"]).handle_message(9, true)).is_empty()
        );
    }

    /// 0x007369F0: the old class's unselect comes before the new class's select (0x00736AB1, then 0x00736B2B), and the
    /// same class as old and new still raises both.
    #[test]
    fn the_old_class_is_unselected_before_the_new_is_selected() {
        let ints = |tokens: &[&str]| -> Vec<Vec<i32>> {
            delivered(&Select::parse(SelectKind::Class, tokens).handle_message(9, true))
                .iter()
                .map(|e| e.ints.clone())
                .collect()
        };
        assert_eq!(ints(&["130", "2", "3", "0"]), vec![vec![2, 0], vec![3, 1]]);
        assert_eq!(ints(&["130", "3", "3", "0"]), vec![vec![3, 0], vec![3, 1]]);
    }

    /// 0x007369F0: each class event's object 0 is the message's creature (+4, 0x00736A6C and 0x00736AE6).
    #[test]
    fn both_class_events_are_for_the_messages_creature() {
        let steps = Select::parse(SelectKind::Class, &["130", "2", "3", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|e| e.objects == [130]));
    }

    /// 0x007369F0: each class event goes at once to the module, as its creator and target (`DeliverNow(module, module,
    /// 10, …)` at 0x00736AB1 and 0x00736B2B).
    #[test]
    fn both_class_events_are_delivered_on_the_module() {
        let steps = Select::parse(SelectKind::Class, &["130", "2", "3", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|e| e.creator == 9 && e.target == 9));
    }

    /// 0x007369F0: only a nonzero update flag (0x00736B30), after both events, rebuilds the paper creature for a class
    /// (kind 2, 0x00736B3A) and then loads the head's first preset if there is a paperdoll (0x00736B4B, 0x00736B57).
    #[test]
    fn the_class_update_rebuilds_after_the_events() {
        assert_eq!(SelectKind::Class.paper_kind(), 2);
        let steps = Select::parse(SelectKind::Class, &["130", "2", "3", "1"]).handle_message(9, true);
        assert_eq!(steps.len(), 4);
        assert!(matches!(&steps[0], SelectStep::DeliverNow(_)));
        assert!(matches!(&steps[1], SelectStep::DeliverNow(_)));
        assert_eq!(steps[2], SelectStep::RebuildPaperCreature(2));
        assert_eq!(steps[3], SelectStep::LoadHeadPreset);
        let steps = Select::parse(SelectKind::Class, &["130", "2", "3", "1"]).handle_message(9, false);
        assert_eq!(steps.last(), Some(&SelectStep::RebuildPaperCreature(2)));
        let steps = Select::parse(SelectKind::Class, &["130", "2", "3", "0"]).handle_message(9, true);
        assert!(steps.iter().all(|s| matches!(s, SelectStep::DeliverNow(_))));
    }

    /// 0x007369F0: every class message is handled (AL = 1 at 0x00736B5C), even one that raises nothing: its name is always
    /// a select, and its handling never fails.
    #[test]
    fn every_class_message_is_handled() {
        assert_eq!(SelectKind::from_name("CharGenSelectClass"), Some(SelectKind::Class));
        for tokens in [&[][..], &["x"][..], &["130", "0", "0", "0"][..]] {
            let s = Select::parse(SelectKind::Class, tokens);
            assert_eq!(s.kind, SelectKind::Class);
            assert!(delivered(&s.handle_message(9, true)).is_empty());
        }
    }

    /// `HandleMessage_CharGenSelectSpecializationMessage` (0x00736B80): a nonzero specialization (message +8) raises one
    /// CHARGEN_SPECIALIZATION event (0x34, 0x00736C0F) whose only int is the specialization (0x00736C16).
    #[test]
    fn a_specialization_is_raised_alone() {
        assert_eq!(CHARGEN_SPECIALIZATION, 0x34);
        let steps = Select::parse(SelectKind::Specialization, &["130", "7", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, CHARGEN_SPECIALIZATION);
        assert_eq!(events[0].ints, [7]);
    }

    /// 0x00736B80: a zero specialization raises no event (0x00736BD6).
    #[test]
    fn a_zero_specialization_raises_nothing() {
        assert!(
            Select::parse(SelectKind::Specialization, &["130", "0", "0"])
                .handle_message(9, true)
                .is_empty()
        );
    }

    /// 0x00736B80: the message is `<creature> <specialization> <update>`. There is no old value, so at most one event is
    /// raised and nothing is unselected, and the update flag is the third word (+0xC, 0x00736C39), not a fourth.
    #[test]
    fn the_specialization_message_has_no_old_value() {
        let s = Select::parse(SelectKind::Specialization, &["130", "7", "1"]);
        assert_eq!((s.creature, s.old, s.new, s.update), (130, 0, 7, true));
        assert_eq!(delivered(&s.handle_message(9, true)).len(), 1);
        let s = Select::parse(SelectKind::Specialization, &["130", "7", "0", "1"]);
        assert!(!s.update);
    }

    /// 0x00736B80: the event's object 0 is the message's creature (+4, 0x00736BFA).
    #[test]
    fn the_specialization_event_is_for_the_messages_creature() {
        let steps = Select::parse(SelectKind::Specialization, &["130", "7", "0"]).handle_message(9, true);
        assert_eq!(delivered(&steps)[0].objects, [130]);
    }

    /// 0x00736B80: the event goes at once to the module, as its creator and target (`DeliverNow(module, module, 10, …)` at
    /// 0x00736C34).
    #[test]
    fn the_specialization_event_is_delivered_on_the_module() {
        let steps = Select::parse(SelectKind::Specialization, &["130", "7", "0"]).handle_message(9, true);
        let e = delivered(&steps)[0];
        assert_eq!((e.creator, e.target), (9, 9));
    }

    /// 0x00736B80: only a nonzero update flag (0x00736C39), after the event, rebuilds the paper creature for a
    /// specialization (kind 4, 0x00736C3F) and loads the head's first preset if there is a paperdoll (0x00736C50). The
    /// update happens even with no specialization.
    #[test]
    fn the_specialization_update_rebuilds_after_the_event() {
        assert_eq!(SelectKind::Specialization.paper_kind(), 4);
        let steps = Select::parse(SelectKind::Specialization, &["130", "7", "1"]).handle_message(9, true);
        assert_eq!(steps.len(), 3);
        assert!(matches!(&steps[0], SelectStep::DeliverNow(_)));
        assert_eq!(steps[1], SelectStep::RebuildPaperCreature(4));
        assert_eq!(steps[2], SelectStep::LoadHeadPreset);
        assert_eq!(
            Select::parse(SelectKind::Specialization, &["130", "0", "1"]).handle_message(9, false),
            vec![SelectStep::RebuildPaperCreature(4)]
        );
        let steps = Select::parse(SelectKind::Specialization, &["130", "7", "0"]).handle_message(9, true);
        assert!(steps.iter().all(|s| matches!(s, SelectStep::DeliverNow(_))));
    }

    /// 0x00736B80: every specialization message is handled (AL = 1 at 0x00736C61), even one that raises nothing.
    #[test]
    fn every_specialization_message_is_handled() {
        assert_eq!(
            SelectKind::from_name("CharGenSelectSpecialization"),
            Some(SelectKind::Specialization)
        );
        for tokens in [&[][..], &["x"][..], &["130", "0", "0"][..]] {
            let s = Select::parse(SelectKind::Specialization, tokens);
            assert_eq!(s.kind, SelectKind::Specialization);
            assert!(s.handle_message(9, true).is_empty());
        }
    }

    /// `HandleMessage_CharGenSelectBackgroundMessage` (0x00736C80): a nonzero old background (+8, 0x00736CD5) raises
    /// CHARGEN_BACKGROUND (0x37, 0x00736D11) with int 0 the old background (0x00736D18) and int 1 = 0, unselected
    /// (0x00736D25).
    #[test]
    fn an_old_background_is_raised_as_unselected() {
        assert_eq!(CHARGEN_BACKGROUND, 0x37);
        let steps = Select::parse(SelectKind::Background, &["130", "4", "0", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, CHARGEN_BACKGROUND);
        assert_eq!(events[0].ints, [4, 0]);
    }

    /// 0x00736C80: a nonzero new background (+0xC, 0x00736D46) raises CHARGEN_BACKGROUND (0x00736D8B) with int 0 the new
    /// background (0x00736D92) and int 1 = 1, selected (0x00736D9F).
    #[test]
    fn a_new_background_is_raised_as_selected() {
        let steps = Select::parse(SelectKind::Background, &["130", "0", "5", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, CHARGEN_BACKGROUND);
        assert_eq!(events[0].ints, [5, 1]);
    }

    /// 0x00736C80: a zero old background raises no unselect event, and a zero new one no select event (0x00736CD8,
    /// 0x00736D4A). Both zero, no event at all.
    #[test]
    fn a_zero_background_raises_nothing_for_it() {
        assert!(
            Select::parse(SelectKind::Background, &["130", "0", "0", "0"])
                .handle_message(9, true)
                .is_empty()
        );
        assert!(
            delivered(&Select::parse(SelectKind::Background, &["130", "0", "0", "1"]).handle_message(9, true))
                .is_empty()
        );
    }

    /// 0x00736C80: the old background's unselect comes before the new one's select (0x00736D41, then 0x00736DBB), and the
    /// same background as old and new still raises both.
    #[test]
    fn the_old_background_is_unselected_before_the_new_is_selected() {
        let ints = |tokens: &[&str]| -> Vec<Vec<i32>> {
            delivered(&Select::parse(SelectKind::Background, tokens).handle_message(9, true))
                .iter()
                .map(|e| e.ints.clone())
                .collect()
        };
        assert_eq!(ints(&["130", "4", "5", "0"]), vec![vec![4, 0], vec![5, 1]]);
        assert_eq!(ints(&["130", "5", "5", "0"]), vec![vec![5, 0], vec![5, 1]]);
    }

    /// 0x00736C80: each background event's object 0 is the message's creature (+4, 0x00736CFC and 0x00736D76), and each
    /// goes at once to the module as its creator and target (`DeliverNow(module, module, 10, …)` at 0x00736D41 and
    /// 0x00736DBB).
    #[test]
    fn both_background_events_are_for_the_creature_on_the_module() {
        let steps = Select::parse(SelectKind::Background, &["130", "4", "5", "0"]).handle_message(9, true);
        let events = delivered(&steps);
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|e| e.objects == [130]));
        assert!(events.iter().all(|e| e.creator == 9 && e.target == 9));
    }

    /// 0x00736C80: the creature id is passed on as a dword, untested (`MOV EAX,[EBX+4]` 0x00736CFC to `SetObject`
    /// 0x00736D0C), so a negative one reaches both events as its bits.
    #[test]
    fn a_negative_background_creature_reaches_the_events_as_its_bits() {
        let steps = Select::parse(SelectKind::Background, &["-1", "4", "5", "0"]).handle_message(9, true);
        assert!(delivered(&steps).iter().all(|e| e.objects == [u32::MAX]));
    }

    /// 0x00736C80: only a nonzero update flag (+0x10, 0x00736DC0), after both events, rebuilds the paper creature for a
    /// background (kind 3, 0x00736DCA) and then loads the head's first preset if there is a paperdoll (0x00736DD9,
    /// 0x00736DE7). The update happens even with no event.
    #[test]
    fn the_background_update_rebuilds_after_the_events() {
        assert_eq!(SelectKind::Background.paper_kind(), 3);
        let steps = Select::parse(SelectKind::Background, &["130", "4", "5", "1"]).handle_message(9, true);
        assert_eq!(steps.len(), 4);
        assert!(matches!(&steps[0], SelectStep::DeliverNow(_)));
        assert!(matches!(&steps[1], SelectStep::DeliverNow(_)));
        assert_eq!(steps[2], SelectStep::RebuildPaperCreature(3));
        assert_eq!(steps[3], SelectStep::LoadHeadPreset);
        assert_eq!(
            Select::parse(SelectKind::Background, &["130", "0", "0", "1"]).handle_message(9, false),
            vec![SelectStep::RebuildPaperCreature(3)]
        );
        let steps = Select::parse(SelectKind::Background, &["130", "4", "5", "0"]).handle_message(9, true);
        assert!(steps.iter().all(|s| matches!(s, SelectStep::DeliverNow(_))));
    }

    /// 0x00736C80: every background message is handled (AL = 1 at 0x00736DEC), even one that raises nothing.
    #[test]
    fn every_background_message_is_handled() {
        assert_eq!(
            SelectKind::from_name("CharGenSelectBackground"),
            Some(SelectKind::Background)
        );
        for tokens in [&[][..], &["x"][..], &["130", "0", "0", "0"][..]] {
            let s = Select::parse(SelectKind::Background, tokens);
            assert_eq!(s.kind, SelectKind::Background);
            assert!(s.handle_message(9, true).is_empty());
        }
    }

    /// `CreateHeroFromChargen` (0x0069DF10): IMPORT_HERO goes through `AddEventDeltaTime(0, 0, ..)` (0x0069E0F3): due now,
    /// behind an event already due, and waiting while the world is held.
    #[test]
    fn create_hero_from_chargen_0x0069e0f3_import_hero_waits_while_held() {
        let mut w = crate::world::World::default();
        w.truncate_queue(0);
        let module = w.module();
        let at = w.now;
        let mut earlier = crate::scripting::events::EventData::new(1);
        earlier.target = module;
        w.queue(crate::scripting::events::Queued {
            at,
            event: earlier,
            script: None,
        });
        w.set_held(true);
        assert!(create_hero_from_chargen(&mut w, saved(), false, |_, _| true, |_| {}));
        assert!(w.pending_events().iter().all(|(_, q)| q.at == at), "due now");
        assert!(
            w.next_given_to().is_none(),
            "every queued event waits while the world is held"
        );
        w.set_held(false);
        let (_, first) = w.next_given_to().unwrap();
        assert_eq!(first.event.kind, 1, "the event queued earlier comes first");
        assert_eq!(w.next_given_to().unwrap().1.event.kind, ENTER_EVENT);
        assert_eq!(w.next_given_to().unwrap().1.event.kind, IMPORT_HERO);
    }

    /// `ResetForCharGen` (0x0069E120): the new hero's ENTER is queued to the module, from the hero (`LoadFromSavegame` ->
    /// `RaiseEntryEvents`).
    #[test]
    fn reset_for_char_gen_0x0069e161_raises_the_heros_enter() {
        let mut w = crate::world::World::default();
        w.truncate_queue(0);
        let hero = reset_for_char_gen(&mut w, |_, _| true);
        let module = w.module();
        assert!(
            w.pending_events()
                .iter()
                .any(|(to, q)| *to == module && q.event.kind == ENTER_EVENT && q.event.creator == hero)
        );
    }

    /// 0x007BB3A0: the selects are the fresh read's (ReadCharFile at 0x007BB4CE, by the listed record's Filename), not
    /// the listed record's, in the order gender, race, class, background.
    #[test]
    fn seeded_selects_come_from_the_file_read_again() {
        let seeded = vec![CharData::from_read(seeded_file("A", 1))];
        let mut asked = None;
        let mut fresh = seeded_file("A", 2);
        fresh.gender = 2;
        fresh.class = 3;
        fresh.background = 4;
        let update = handle_message_update_paper_doll_from_seeded_character(&seeded, 0, Some(7), |name| {
            asked = Some(name.to_owned());
            Some(fresh)
        })
        .unwrap();
        assert_eq!(asked.as_deref(), Some("A.chr"));
        let kinds: Vec<SelectKind> = update.selects.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            [
                SelectKind::Gender,
                SelectKind::Race,
                SelectKind::Class,
                SelectKind::Background
            ]
        );
        let news: Vec<i32> = update.selects.iter().map(|s| s.new).collect();
        assert_eq!(news, [2, 2, 3, 4]);
    }
}
