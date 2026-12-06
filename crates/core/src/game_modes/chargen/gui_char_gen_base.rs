//! `GUI::GUICharGenBase`: the selects, the assigns and the end of character generation.

use crate::game_modes::chargen::CHARGEN_BACKGROUND;
use crate::game_modes::chargen::CHARGEN_CLASS;
use crate::game_modes::chargen::CHARGEN_GENDER;
use crate::game_modes::chargen::CHARGEN_RACE;
use crate::game_modes::chargen::CHARGEN_SPECIALIZATION;

/// A `CharGenSelect*` message's choice (the GUICharGen handlers, GOG 0x00736760 gender, 0x00736860 race, 0x007369F0
/// class, 0x00736B80 specialization, 0x00736C80 background): the event it raises and the paper creature's rebuild kind.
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

/// A `CharGenSelect*` message as the movie sends it, `<creature> <old> <new> <update appearance>` (message +4, +8,
/// +0xC, +0x10; the specialization's is `<creature> <specialization> <update>`, its +8 and +0xC). A missing number
/// is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Select {
    pub kind: SelectKind,
    /// The creature the screen works on (message +4): every event the message raises carries it as object 0
    /// (`SetObject(0, [msg+4])`, 0x007367D6 for the gender; 0x007368DC, 0x00736A6C, 0x00736BFA, 0x00736CFC for the
    /// rest).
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
        // test between), read as every char-gen message reads it.
        let (creature, _, _) = creature_and_two(tokens);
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

    /// The events the message raises, each as its ints, in order. The gender's is raised always, with the new value
    /// only (0x00736760); the specialization's when its value is nonzero, with it alone (0x00736B80); race, class and
    /// background raise one for the old choice (int 1 = 0, "unselected") if it is nonzero, then one for the new (int 1
    /// = 1) if it is (0x00736860, 0x007369F0, 0x00736C80): the script undoes what the old choice gave before it applies
    /// the new.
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

    /// `HandleMessage_CharGenSelectGenderMessage` (0x00736760), and the race's, class's, specialization's and
    /// background's handlers (0x00736860, 0x007369F0, 0x00736B80, 0x00736C80), which work the same way. These are the
    /// steps the screen takes, in order. First, each of the message's events goes at once to the module
    /// (`AIMaster::DeliverNow(module, module, 10, …)`, 0x00736810), with the message's creature as object 0. Then, only
    /// where the update flag is set (0x00736815), the paper creature is rebuilt with the choice's kind
    /// (`RebuildPaperCreature` 0x007356F0, 0x0073681B). Last, if the screen has a paperdoll (+0x110, 0x0073682A), the
    /// head's first preset is loaded (`LoadHeadPreset(0.0, true, false)` 0x0080AC50, 0x00736838). Every such message is
    /// handled (0x0073683D).
    pub fn handle_message(&self, module: u32, paperdoll: bool) -> Vec<SelectStep> {
        let mut steps: Vec<SelectStep> = self
            .events()
            .into_iter()
            .map(|ints| {
                let mut e = crate::scripting::events::EventData::new(self.kind.event());
                e.creator = module;
                e.target = module;
                e.data.set_objects(vec![self.creature]);
                e.data.set_ints(ints);
                SelectStep::DeliverNow(Box::new(e))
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
    DeliverNow(Box<crate::scripting::events::EventData>),
    /// The paper creature made again from the hero, with this kind (`RebuildPaperCreature` 0x007356F0).
    RebuildPaperCreature(i32),
    /// The paperdoll's first head preset loaded, so the sliders go back to its values (`LoadHeadPreset` 0x0080AC50).
    LoadHeadPreset,
}

/// A `<creature> <a> <b>` message's three dwords (message +4, +8, +0xC), each 0 where it is missing or not a number.
/// The creature is read whole (one above i32's range) or as its bits (a negative one).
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

/// A `CharGenAssignAttribute` message as the movie sends it, `<creature> <attribute> <points>` (message +4, +8, +0xC).
/// A missing number is 0; the points are negative for a refund.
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
    /// (`[event+0x20] = 0x32`, 0x007FCE0C) from the module to the module, object 0 the message's creature (0x007FCE07),
    /// int 0 the attribute (0x007FCE1B) and int 1 the points (0x007FCE28), delivered at once
    /// (`AIMaster::DeliverNow(module, module, 10, event)` 0x007FCE3D). The message is always handled (`MOV AL,1`
    /// 0x007FCE42).
    pub fn handle_message(&self, module: u32) -> crate::scripting::events::EventData {
        let mut e = crate::scripting::events::EventData::new(crate::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES);
        e.creator = module;
        e.target = module;
        e.data.set_objects(vec![self.creature]);
        e.data.set_ints(vec![self.attribute, self.points]);
        e
    }
}

/// A `CharGenAssignAbility` message as the movie sends it, `<creature> <ability> <specialization>` (message +4, +8,
/// +0xC). A missing number is 0; the ability is negative where it is taken back, and int 1 is 0 for a skill, talent or
/// spell.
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
    /// handled (`XOR AL,AL` 0x007FCF44): `None`. Else one ASSIGN_ABILITIES event (`[event+0x20] = 0x33`, 0x007FCEF7)
    /// from the module to the module, object 0 the message's creature (0x007FCEF2), int 0 the ability (0x007FCF06) and
    /// int 1 the specialization flag (0x007FCF13), delivered at once (`AIMaster::DeliverNow(module, module, 10, event)`
    /// 0x007FCF28); the message is handled (`MOV AL,1` 0x007FCF2D). The app's own null test (0x007FCE8A) is left: the
    /// world is handed in, always there.
    pub fn handle_message(&self, world: &crate::world::World) -> Option<crate::scripting::events::EventData> {
        let module = world.module();
        world.get(module)?;
        let mut e = crate::scripting::events::EventData::new(crate::gui::levelup::CHARGEN_ASSIGN_ABILITIES);
        e.creator = module;
        e.target = module;
        e.data.set_objects(vec![self.creature]);
        e.data.set_ints(vec![self.ability, self.specialization]);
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

/// A `CharGenEnd` message as the movie sends it, `<creature> <mode> <exit point>` (message +4, +8, +0xC): the creature
/// the screen made or levelled up, the mode (0 creation, 1 the level-up) and the movie's exit point. A missing number
/// is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharGenEnd {
    /// Message +4, passed on as it is as the event's object 0 (`MOV EAX,[EBP+0x4]` 0x007FCBD4 to `SetObject`
    /// 0x007FCBE0).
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
    /// The loading mode asked for, forced, with an area transition's loading data (`SetGameMode(9, 1, data)` at
    /// 0x007FCB35, the data `GameModeLoadingData_transition(7, ...)` 0x006C5640 at 0x007FCB1D):
    /// [`GameMode::Loading`](crate::gui::GameMode) and
    /// [`LoadKind::AreaTransition`](crate::gui::mode_effects::LoadKind).
    SetGameModeLoading,
    /// The online telemetry ([`CHAR_GEN_END_TELEMETRY_GROUP`], [`CHAR_GEN_END_TELEMETRY_KIND`],
    /// [`CHAR_GEN_END_TELEMETRY_VALUE`]; `ForScript_SendOnlineTelemetry` 0x0047D4D0 at 0x007FCB8E).
    SendOnlineTelemetry,
    /// The CHARGEN_END event, run at once on the module (`AIMaster::DeliverNow` 0x0064AD80 at 0x007FCC16).
    DeliverNow(Box<crate::scripting::events::EventData>),
    /// The story so far recorded (`SaveGame::RecordStorySoFarLevelUp` 0x00646740, at 0x007FCCA5 or 0x007FCCBE).
    RecordStorySoFarLevelUp,
    /// The creation screen's paperdoll's portrait made again (`GUIPaperdoll::UpdateCharacterPortrait` 0x007B2AF0 at
    /// 0x007FCD02).
    UpdateCharacterPortrait,
    /// Then the hero's stats written (`WriteHeroStatsXml` 0x007B8ED0 at 0x007FCD0D).
    WriteHeroStatsXml,
    /// The events due drained, unbudgeted (`AIMaster::Update(0)` 0x0064AF00 at 0x007FCD26,
    /// [`crate::vm::events::dispatch`](crate::scripting::events::dispatch)).
    AiMasterUpdate,
    /// The `CharGenCreature` token cleared (`TokenManager::ClearObject` 0x005C6710 at 0x007FCD5B).
    ClearCharGenCreature,
}

/// `GUI::GUICharGenBase::HandleMessage_AutoLevelUpMessage` (0x007FCF60): a creature's auto level-up, which
/// `GameModeExplore::AutoLevelUpParty` (0x0070D760) sends each member it finds. CHARGEN_AUTOLEVEL
/// ([`crate::gui::levelup::CHARGEN_AUTOLEVEL`], 0x007FCFDE) from the module to the module (the module's object,
/// `GetModule` 0x005D4FC0 at 0x007FCF89, its id from +4 at 0x007FCF91), object 0 the message's creature (its +4,
/// `SetObject(0, ..)` 0x007FCFB4), no ints and no strings, is delivered at once (`DeliverNow(module, module, 10,
/// event)`, 0x0064AD80 at 0x007FCFF3); the handler answers handled (1).
///
/// Left to Rust's values: the event's allocation (0x50 bytes, `operator new` 0x00413660 at 0x007FCF9A) and its null
/// test.
pub fn handle_message_auto_level_up_message(module: u32, creature: u32) -> crate::scripting::events::EventData {
    let mut e = crate::scripting::events::EventData::new(crate::gui::levelup::CHARGEN_AUTOLEVEL);
    e.creator = module;
    e.target = module;
    e.data.set_objects(vec![creature]);
    e
}

/// `GUI::GUICharGenBase::HandleMessage_CharGenEndMessage` (0x007FCA90): the end of creation (mode 0) or of a level-up
/// (any other mode). With no module (`GetModule` 0x005D4FC0, the jump at 0x007FCAD8) only the `CharGenCreature` token
/// is cleared. Else, in order:
/// - creation's end asks for the loading mode (0x007FCADE to 0x007FCB35); a level-up's, for the hero (the party's,
///   `CCParty::GetHero` 0x0062F390) ended at exit point 1 (0x007FCB4E, 0x007FCB53), sends the online telemetry;
/// - CHARGEN_END ([`crate::gui::levelup::CHARGEN_END`], `[event+0x20] = 0x3B` at 0x007FCBE5) from the module to the
///   module (event +0x24, 0x007FCBD1), object 0 the message's creature, int 0 its mode (0x007FCBF4) and int 1 its exit
///   point (0x007FCC01), is delivered at once (`DeliverNow(module, module, 10, event)`);
/// - where the app has its save-game object (`save_game`, app +0x14C, 0x007FCC29) and the party's hero is a creature
///   (`GetCreatureById` 0x005D58C0, 0x007FCC5F): creation's end records the story so far and, where the creation screen
///   has its paperdoll (`paperdoll`: the GUI manager's screen 1 a `GUICharGen`, its +0x110, 0x007FCCF4 and 0x007FCCFE),
///   makes its portrait again and writes the hero's stats; a level-up's records the story so far only where the hero
///   ended it at exit point 1 and its level-up flag (+0xB84's byte +0xC, `GetByte_0xC` 0x00838210 at 0x007FCC6D) is
///   clear;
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
        e.data.set_objects(vec![message.creature]);
        e.data.set_ints(vec![message.mode, message.exit]);
        steps.push(CharGenEndStep::DeliverNow(Box::new(e)));
        let hero_creature = world
            .get(hero)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
        if save_game && hero_creature {
            if creation {
                // 0x007FCCB2: with the flag clear and the hero's own end (0x007FCC97 taken) or not (0x007FCCAC's mode
                // 0).
                steps.push(CharGenEndStep::RecordStorySoFarLevelUp);
                if paperdoll {
                    steps.push(CharGenEndStep::UpdateCharacterPortrait);
                    steps.push(CharGenEndStep::WriteHeroStatsXml);
                }
            } else if heros_end && !world.interface().can_level_up.contains(&hero) {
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
