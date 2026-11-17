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
fn creature_and_two(tokens: &[&str]) -> (u32, i32, i32) {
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

/// A `CharGenSelectAppearanceAndSoundSet` message as the movie sends it, `<creature> <n> <sound set>` (message +4, +8,
/// +0xC). The handler reads only +4 (`MOV EAX,[EBX+0x4]` at 0x00736E86) and +0xC (`ADD EBX,0xC` at 0x00736E9B), so
/// the second word goes nowhere. A missing creature is 0, a missing set empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectAppearanceAndSoundSet {
    /// The creature the screen works on (message +4), passed on as it is as the event's object 0 (`MOV EAX,[EBX+4]`
    /// 0x00736E86 to `SetObject` 0x00736E96).
    pub creature: u32,
    /// The sound set's name (the string at message +0xC, `ADD EBX,0xC` 0x00736E9B to `SetString` 0x00736EAA).
    pub sound_set: String,
}

/// One step of [`handle_message_char_gen_select_appearance_and_sound_set`], in order.
#[derive(Clone, Debug, PartialEq)]
pub enum AppearanceAndSoundSetStep {
    /// The event, run at once on the module (`AIMaster::DeliverNow` 0x0064AD80 at 0x00736EC0).
    DeliverNow(crate::scripting::events::EventData),
    /// The screen's paperdoll writes the paper creature's portrait record to the save
    /// (`GUIPaperdoll::SavePortraitSettingsToPlayerChar` 0x007FECF0 at 0x00736ECF, [`PortraitRecord::save_portrait_settings_to_player_char`]).
    SavePortraitSettingsToPlayerChar,
    /// Then commits the head (`GUIPaperdoll::CommitHeadMorph` 0x00803000 at 0x00736EDA, [`commit_head_morph`]).
    CommitHeadMorph,
}

impl SelectAppearanceAndSoundSet {
    /// The message's arguments (the text after its name, split at spaces).
    pub fn parse(tokens: &[&str]) -> Self {
        let (creature, _, _) = creature_and_two(tokens);
        let sound_set = match tokens {
            [_, _, set, ..] => (*set).to_owned(),
            _ => String::new(),
        };
        Self { creature, sound_set }
    }
}

/// One step of [`handle_message_char_gen_start_message`], in order.
#[derive(Clone, Debug, PartialEq)]
pub enum CharGenStartStep {
    /// The screen's paperdoll takes its source creature again (`GUIPaperdoll::RefreshSourceCreature` 0x007B8870 at
    /// 0x007366AE), where the screen has one (+0x110).
    RefreshSourceCreature,
    /// The event, run at once on the module (`AIMaster::DeliverNow` 0x0064AD80 at 0x00736742).
    DeliverNow(crate::scripting::events::EventData),
}

/// `GUI::GUICharGen::HandleMessage_CharGenStartMessage` (0x00736680): creation's start. Where the screen has its paperdoll
/// it refreshes its source creature first. Then CHARGEN_START ([`CHARGEN_START`], `[event+0x20] = 0x2C` at 0x0073671D)
/// from the module to it, or from and to OBJECT_INVALID where there is none (`OR EDI,0xFFFFFFFF` at 0x007366B9),
/// object 0 the message's creature (+4, 0x00736708) and int 0 its mode (+8, 0x00736724), is delivered at once.
pub fn handle_message_char_gen_start_message(
    world: &crate::world::World,
    creature: u32,
    mode: i32,
    paperdoll: bool,
) -> Vec<CharGenStartStep> {
    let module = Some(world.module())
        .filter(|m| world.get(*m).is_some())
        .unwrap_or(crate::scripting::value::OBJECT_INVALID);
    let mut steps = Vec::new();
    if paperdoll {
        steps.push(CharGenStartStep::RefreshSourceCreature);
    }
    steps.push(CharGenStartStep::DeliverNow(module_event(
        module,
        CHARGEN_START,
        creature,
        mode,
    )));
    steps
}

/// `GUI::GUILevelUp::HandleMessage_CharGenStartMessage` (0x00733D10): the level-up screen's start, CHARGEN_START
/// (`[event+0x20] = 0x2C` at 0x00733D8C) from the module to it, object 0 the message's creature (+4, 0x00733D77) and int 0
/// its mode (+8, 0x00733D93), delivered at once (0x00733DB1); handled (`MOV AL,1` at 0x00733DB6). The module is taken with
/// no test (`GetModule` 0x005D4FC0 at 0x00733D3A, its +4 read at once), so the screen has no paperdoll step and no
/// OBJECT_INVALID case.
pub fn level_up_handle_message_char_gen_start_message(
    module: u32,
    creature: u32,
    mode: i32,
) -> crate::scripting::events::EventData {
    module_event(module, CHARGEN_START, creature, mode)
}

/// `GUI::GUILevelUp::HandleMessage_CharGenSelectLevelupClassMessage` (0x00733DD0): the level-up screen's specialization,
/// SELECT_LEVELUP_CLASS ([`CHARGEN_SPECIALIZATION`], `[event+0x20] = 0x34` at 0x00733E4C) from the module to it, object 0
/// the message's creature (+4, 0x00733E37) and int 0 the class (+8, 0x00733E53), delivered at once (0x00733E71); handled
/// (`MOV AL,1` at 0x00733E76). The module is taken with no test, as the start's.
pub fn level_up_handle_message_char_gen_select_levelup_class_message(
    module: u32,
    creature: u32,
    class: i32,
) -> crate::scripting::events::EventData {
    module_event(module, CHARGEN_SPECIALIZATION, creature, class)
}

/// An event of `kind` from `module` to it, object 0 `creature` and int 0 `int`: the shape these handlers share.
fn module_event(module: u32, kind: i32, creature: u32, int: i32) -> crate::scripting::events::EventData {
    let mut e = crate::scripting::events::EventData::new(kind);
    e.creator = module;
    e.target = module;
    e.objects = vec![creature];
    e.ints = vec![int];
    e
}

/// The name an unnamed hero is given: the string at 0x00B1B250 (`CharGenSelectNameMessage`'s, pushed at 0x00736F66).
pub const UNNAMED_HERO: &str = "Hero";

/// One step of [`handle_message_char_gen_select_name_message`], in order.
#[derive(Clone, Debug, PartialEq)]
pub enum SelectNameStep {
    /// The screen's `TempCharName` (+0xE8) is set to this and its observers told (its slot +0x24, 0x00736F9F): an empty
    /// name became [`UNNAMED_HERO`].
    WriteTempCharName(String),
    /// The event, run at once on the module (`AIMaster::DeliverNow` 0x0064AD80 at 0x00737005).
    DeliverNow(crate::scripting::events::EventData),
    /// The party's hero set to the creature of that id (`GetCreatureById` 0x005D58C0 at 0x00737016, `CCParty::SetHero`
    /// 0x00630240 at 0x00737025, core's [`crate::game::party::names::set_hero`]): its first name, and the dog's by its background.
    SetHero(u32),
}

/// `GUI::GUICharGen::HandleMessage_CharGenSelectNameMessage` (0x00736F00): the review page's name. `creature` is the
/// message's (+4), `temp_name` the screen's `TempCharName` (+0xE8), which the movie writes before it sends the message
/// (CharGen.as's CompleteChargen). The module is the one `GetModule` (0x005D4FC0) gives, or OBJECT_INVALID where there is none
/// (`OR EBP,0xFFFFFFFF` at 0x00736F2F, the test at 0x00736F3B). Where the name is empty (its length, 0x00736F64) it becomes
/// [`UNNAMED_HERO`], written back to the screen. Then a SELECT_NAME event ([`CHARGEN_NAME`], `[event+0x20] = 0x31` at
/// 0x00736FDE) from the module to it (event +0x24 at 0x00736FCC, `DeliverNow(module, module, 10, event)`), object 0 the
/// creature (0x00736FD7) and string 0 the name (0x00736FEF), is delivered at once, and the creature made the party's hero.
/// The message is always handled (`MOV AL,1` at 0x0073702A).
pub fn handle_message_char_gen_select_name_message(
    world: &crate::world::World,
    creature: u32,
    temp_name: &str,
) -> Vec<SelectNameStep> {
    let module = Some(world.module())
        .filter(|m| world.get(*m).is_some())
        .unwrap_or(crate::scripting::value::OBJECT_INVALID);
    let mut steps = Vec::new();
    let name = if temp_name.is_empty() {
        steps.push(SelectNameStep::WriteTempCharName(UNNAMED_HERO.to_owned()));
        UNNAMED_HERO.to_owned()
    } else {
        temp_name.to_owned()
    };
    let mut e = crate::scripting::events::EventData::new(CHARGEN_NAME);
    e.creator = module;
    e.target = module;
    e.objects = vec![creature];
    e.strings = vec![name];
    steps.push(SelectNameStep::DeliverNow(e));
    steps.push(SelectNameStep::SetHero(creature));
    steps
}

/// `GUI::GUICharGen::HandleMessage_CharGenSelectAppearanceAndSoundSetMessage` (0x00736E10): the voice page's choice. The
/// module is the one `GetModule` (0x005D4FC0) gives, or OBJECT_INVALID where there is none (`OR EDI,0xFFFFFFFF` at
/// 0x00736E3D, the test at 0x00736E45); with or without one, a SELECT_SOUNDSET event ([`CHARGEN_VOICE`], `[event+0x20] =
/// 0x30` at 0x00736EA3) from it to it (event +0x24 the module at 0x00736E83, `DeliverNow(module, module, 10, event)`),
/// object 0 the message's creature and string 0 its set, is delivered at once. Then, only where the screen has a
/// paperdoll (+0x110, 0x00736ECB), the portrait is saved and the head committed. The message is always handled (`MOV
/// AL,1` at 0x00736EDF).
pub fn handle_message_char_gen_select_appearance_and_sound_set(
    world: &crate::world::World,
    message: &SelectAppearanceAndSoundSet,
    paperdoll: bool,
) -> Vec<AppearanceAndSoundSetStep> {
    let module = Some(world.module())
        .filter(|m| world.get(*m).is_some())
        .unwrap_or(crate::scripting::value::OBJECT_INVALID);
    let mut e = crate::scripting::events::EventData::new(CHARGEN_VOICE);
    e.creator = module;
    e.target = module;
    e.objects = vec![message.creature];
    e.strings = vec![message.sound_set.clone()];
    let mut steps = vec![AppearanceAndSoundSetStep::DeliverNow(e)];
    if paperdoll {
        steps.push(AppearanceAndSoundSetStep::SavePortraitSettingsToPlayerChar);
        steps.push(AppearanceAndSoundSetStep::CommitHeadMorph);
    }
    steps
}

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
    f: &mut crate::scripting::functions::Functions<'_>,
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

/// A step of [`handle_message_char_gen_start_appearance_scene_message`], in the order the screen takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceSceneStep {
    /// `CAppearance::ResetHead` (0x0074BA60 at 0x00739E44) on the paper creature's appearance.
    ResetHead,
    /// `GUIPaperdoll::ClearPlayerCharMorph` (0x007FEED0 at 0x00739E4F): the save's head for the hero forgotten.
    ClearPlayerCharMorph,
    /// The head begun over: the paperdoll's first head preset loaded (`LoadHeadPreset(0.0, false, false)` 0x0080AC50 at
    /// 0x00739E7A), and the paper creature's portrait record given the portraits table's Default row's camera (0x00739E99,
    /// 0x00739FDB to 0x0073A042).
    BeginOver,
    /// The sliders made again from the editor as it then is (`BuildSliderEntries` 0x0080ADA0 at 0x0073A0B1, then the
    /// `AddAppearanceSlider` 0x00739B10 calls); with no [`AppearanceSceneStep::BeginOver`] before, the values the page left
    /// them at.
    MakeSliders,
}

/// `GUI::GUICharGen::HandleMessage_CharGenStartAppearanceSceneMessage` (0x00739D20): the appearance page's start, from the
/// message's two words (`forward`, +4, and `seeded`, +8). The head is reset and the save's head for the hero forgotten
/// first, whichever page it is. Going forward (`forward` 1, `CMP [EBX+4],EBP` with EBP 1 at 0x00739E5B) with `seeded` 0
/// (0x00739E64) the head is begun over; otherwise the editor and the portrait record stay as the page left them. The
/// sliders are made again either way.
pub fn handle_message_char_gen_start_appearance_scene_message(forward: i32, seeded: i32) -> Vec<AppearanceSceneStep> {
    use AppearanceSceneStep::*;
    let mut steps = vec![ResetHead, ClearPlayerCharMorph];
    if forward == 1 && seeded == 0 {
        steps.push(BeginOver);
    }
    steps.push(MakeSliders);
    steps
}

/// `GUI::HasSavedPlayerMorph` (0x007FEF20): whether the save holds a head for the hero. `saved` is the save's morph field
/// for the hero (SavegamePlayerMorph 16950, `PUSH 0x4236` at 0x007FEF44, in the record `GetPlayerCharCharStruct`
/// 0x00643420 gives); none where the save has no such record (0x007FEF3C) or the record no such field (0x007FEF5C), which
/// answer false. Otherwise the answer is whether the field's list has any bytes (`Gff4::BlockRef::GetListCount` 0x004DB2A0,
/// `SETNZ` at 0x007FEF69): a field emptied (`ClearPlayerCharMorph` 0x007FEED0) holds no head.
pub fn has_saved_player_morph(saved: Option<&[u8]>) -> bool {
    saved.is_some_and(|morph| !morph.is_empty())
}

/// `GUI::GUICharGen::RebuildPaperCreature` (0x007356F0): whether a choice's message makes the paper creature again
/// (`GUIPaperdoll::SetCreature(creature, 1, 1, kind)` 0x007BC110 at 0x00735735, with the creature's model allowed to be
/// built first, its +0x7B4 cleared at 0x00735728). It does where the screen has a paperdoll (+0x110, 0x0073570C) and its
/// creature (+0xC0, `GetCreatureById` 0x005D58C0) is found (0x00735712), and only then is the save asked whether it holds
/// the hero's head (`HasSavedPlayerMorph` 0x007FEF20 at 0x00735716, [`has_saved_player_morph`]): one that does leaves the
/// paper creature as it is (0x0073571D).
pub fn rebuild_paper_creature(paperdoll: bool, creature: bool, saved_morph: impl FnOnce() -> bool) -> bool {
    paperdoll && creature && !saved_morph()
}

/// The name the Preset slider stands on, for the file (`WriteCharFile` 0x007BE490, its field 0x3D0FD): the entry of the
/// hero's race and gender's list (`CharGenMorphConfig`'s at `GetHeroRaceGenderIndex` + 1, 0x007BFB0F to 0x007BFB2D) at
/// the slider's value (paperdoll +0x298) with its fraction cut off, not rounded: the FPU is set to chop for the one store
/// (`OR EAX,0xC00` at 0x007BFB34, `FISTP qword` at 0x007BFB46). The index is the low dword of that whole number
/// (0x007BFB4A), compared unsigned with the list's size (`JNC` at 0x007BFB6E), so a value in (-1, 0) is entry 0 and one
/// at -1 or below, or at the size or past it, gives "" (the empty default at 0x007BFB81).
pub fn preset_name(heads: &[String], slider: f32) -> &str {
    let at = slider as i64 as u32;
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

/// The scene `CharGenSaveInfo` shows while it writes and closes after: 0x24 (`PUSH 0x24` at 0x00737228 and 0x007373FB),
/// Saving, the `savescreen` movie (DAOLib dev/GUI.md, the scene table).
pub const SAVE_INFO_SCENE: i32 = 0x24;

/// One step of [`handle_message_char_gen_save_info_message`], in order, for the host to carry out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveInfoStep {
    /// The scene shown (the GUI system's slot +0x34, `ShowScene`, at 0x0073722A): [`SAVE_INFO_SCENE`].
    ShowScene(i32),
    /// The creation screen's paperdoll writes the hero's pictures (`GameModeCharGen::RefreshPaperdoll` 0x00719490 at
    /// 0x00737249: where the GUI system's screen 1 is there with its byte +0xBC set, its paperdoll's
    /// `UpdateCharacterPortrait` 0x007B2AF0, [`crate::interface::paperdoll::update_character_portrait`]).
    RefreshPaperdoll,
    /// The screen's paperdoll (+0x110) writes the character file to this path (`GUIPaperdoll::WriteCharFile` 0x007BE490
    /// at 0x0073739F, [`CharData::for_writing`]); none where the hero's name cannot be a file's ([`chr_path`]), for which
    /// the writer's `fopen` fails.
    WriteCharFile(Option<std::path::PathBuf>),
    /// The scene closed (the GUI system's slot +0x38 at 0x007373FD): [`SAVE_INFO_SCENE`].
    CloseScene(i32),
}

/// `GUI::GUICharGen::HandleMessage_CharGenSaveInfoMessage` (0x007371C0), which the review page's Save button sends
/// (DAOLib dev/CHARGEN.md): the hero written as a character file. Nothing is done unless the mode controller has its
/// character-creation mode (slot 0xB of its modes, `[[controller+0x58]+0x2C]`, the `JZ` at 0x00737217: `chargen_mode`).
/// With it, in order:
/// - the Saving scene is shown;
/// - the hero's folder is named and made (`SaveGame::CreateCharacterFolder` 0x00645FC0 at 0x0073723E,
///   [`crate::gui::panels::saves::create_character_folder`] with `folder`, `players`, `new_folder_name` and
///   `create_directory`), and only where it was made (`JZ` at 0x00737245) the paperdoll writes the hero's pictures;
/// - the file's path is made, made folder or not: the PLAYERS alias (0x00ADFBE8 through `Aliases::Find` 0x004CA8D0), the
///   save's folder (+0x18, 0x00737305), `\` (0x00ADEBDC), the name of the party's hero (`CCParty::GetHero` 0x0062F390,
///   `GetCreatureById` 0x005D58C0, its name's text at +0xD4, 0x0073726E to 0x0073727B) or [`UNNAMED_HERO`] where the
///   hero is no creature (0x00B04D58, the `JZ` at 0x0073726C), and `.chr` (0x00B1B258): [`chr_path`]. The paperdoll
///   writes the file there;
/// - the Saving scene is closed.
///
/// The message is handled whatever was done (`MOV AL,1` at 0x0073742A, the gate's jump landing on it), so the steps
/// are the whole answer.
///
/// Left: the app with no save-game object (+0x14C null, the `JZ` at 0x0073723A) skips the folder's making and then
/// reads the folder's name through the null (`ADD ESI,0x18` at 0x00737305); the client is made with its `SaveGame`
/// and the message comes from a creation screen inside a game, so the game cannot reach it (as for
/// [`crate::interface::paperdoll::update_character_portrait`]).
pub fn handle_message_char_gen_save_info_message(
    world: &crate::world::World,
    chargen_mode: bool,
    folder: &mut Option<String>,
    players: &std::path::Path,
    new_folder_name: impl FnOnce() -> String,
    create_directory: impl FnOnce(&std::path::Path) -> bool,
) -> Vec<SaveInfoStep> {
    if !chargen_mode {
        return Vec::new();
    }
    let mut steps = vec![SaveInfoStep::ShowScene(SAVE_INFO_SCENE)];
    if crate::gui::panels::saves::create_character_folder(folder, players, new_folder_name, create_directory) {
        steps.push(SaveInfoStep::RefreshPaperdoll);
    }
    let hero_name = world
        .get(world.hero())
        .filter(|c| c.kind == crate::world::state::object::ObjectType::Creature)
        .map(|c| c.strings.get("name").map_or("", String::as_str));
    let path = chr_path(players, folder.as_deref().unwrap_or_default(), hero_name);
    steps.push(SaveInfoStep::WriteCharFile(path));
    steps.push(SaveInfoStep::CloseScene(SAVE_INFO_SCENE));
    steps
}

/// `CCPlayer::ResetForCharGen` (0x0069E120), which the creation screen's `CharGenResetCreature` runs (0x00738410, the call at
/// 0x0073848E) as its first scene starts: the play time back to 0 (`ResetPlayTime` 0x0069D2B0, the call at 0x0069E124), the
/// hero deleted where there is one (its deleting destructor, slot 0, at 0x0069E14B; none skips it, 0x0069E141), the pool and
/// the party deleted (`DestroyParty` 0x0069DDA0) and a new party made (`CreateParty(-1)` 0x0069D200), then the hero made
/// afresh as a new game makes it (`LoadFromSavegame(NULL)` 0x0069DBB0 with no game loading: `CreateHero(-1, no record,
/// NULL)` 0x0069D910, [`crate::game::party::player::create_hero`]: `load_template` lays [`crate::game::party::player::DEFAULT_PLAYER`]
/// over the new creature and answers whether it could, the hero deleted where it could not; then
/// [`crate::game::party::player::load_from_savegame`]: `RaiseEntryEvents` 0x0069DA70 where the party's hero is there, none
/// where the template's load left none). Answers the new hero's id, which is no object once a failed load has deleted it.
pub fn reset_for_char_gen(
    world: &mut crate::world::World,
    load_template: impl FnOnce(&mut crate::world::World, u32) -> bool,
) -> u32 {
    world.reset_play_time();
    let old = world.hero();
    if world.get(old).is_some() {
        world.destroy(old);
    }
    crate::game::party::player::destroy_party(world);
    world.create_party();
    crate::game::party::player::create_hero(world, load_template);
    let hero = world.hero();
    // The rest of `LoadFromSavegame(NULL)` (0x0069E161): the party's hero must be there for its entry events; the answer
    // is dropped (the exe's call returns nothing, 0x0069E166).
    crate::game::party::player::load_from_savegame(world);
    hero
}

/// One step of [`handle_message_char_gen_reset_creature_message`], in order, for the host to carry out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResetCreatureStep {
    /// The `CharGenCreature` token cleared (`TokenManager::ClearObject` 0x005C6710 at 0x00738466).
    ClearCharGenCreature,
    /// The paperdoll given the new hero with its preset reloaded (`GUIPaperdoll::Refresh(hero, 1, 1)` 0x007B8470 at
    /// 0x007384C4): the Preset slider put at 0 (`FLDZ` at 0x007B84DD) and that entry's head loaded, the paper creature
    /// made again.
    RefreshPaperdoll(u32),
    /// `CharGenCreature` published as the new hero (`SetObject` 0x005C6650 at 0x00738510).
    SetCharGenCreature(u32),
}

/// `GUI::GUICharGen::HandleMessage_CharGenResetCreatureMessage` (0x00738410), which the movie sends as creation's first
/// scene starts: `CharGenCreature` cleared, the player reset for creation ([`reset_for_char_gen`], `ResetForCharGen`
/// 0x0069E120 at 0x0073848E, `load_template` passed on), then the party's hero after the reset (`CCParty::GetHero`
/// 0x0062F390 at 0x0073849C, `GetCreatureById` 0x005D58C0) made the screen's creature (+0xC0, 0x007384BE), given to the
/// paperdoll and published as `CharGenCreature`. The message is always handled (`MOV AL,1` at 0x00738537).
///
/// Left, as the game cannot reach them:
/// - No player on the client (`JZ` at 0x0073848A) skips the reset, and the very next instruction reads that null
///   player's party (`[ESI+0x58]`, 0x00738493): the client holds its player throughout creation.
/// - No hero creature after the reset: the null test at 0x007384CB comes after the hero's id is read through that
///   pointer (`Attribute::Get` of hero+4, `[ECX+0xC]`, at 0x007384AE), which faults on none. The reset leaves none only
///   where the default player's template cannot be loaded (`CreateHero` 0x0069D910), and every install has it. The steps
///   so carry the world's hero as it stands after the reset.
pub fn handle_message_char_gen_reset_creature_message(
    world: &mut crate::world::World,
    load_template: impl FnOnce(&mut crate::world::World, u32) -> bool,
) -> Vec<ResetCreatureStep> {
    let mut steps = vec![ResetCreatureStep::ClearCharGenCreature];
    reset_for_char_gen(world, load_template);
    let hero = world.hero();
    steps.push(ResetCreatureStep::RefreshPaperdoll(hero));
    steps.push(ResetCreatureStep::SetCharGenCreature(hero));
    steps
}

/// One step of [`handle_message_update_hero_appearance_message`], in order, for the host to carry out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateHeroAppearanceStep {
    /// The `CharGenCreature` token cleared (`TokenManager::ClearObject` 0x005C6710 at 0x007385A6), before the import.
    ClearCharGenCreature,
    /// The paperdoll given the imported hero without its preset reloaded (`GUIPaperdoll::Refresh(hero, 0, 1)` 0x007B8470
    /// at 0x00738624): the head stays as the hero brought it and the paper creature is made again.
    RefreshPaperdoll(u32),
    /// `CharGenCreature` published as the imported hero (`SetObject` 0x005C6650 at 0x00738670).
    SetCharGenCreature(u32),
}

/// What [`handle_message_update_hero_appearance_message`] did: its steps and whether the message was handled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateHeroAppearance {
    pub steps: Vec<UpdateHeroAppearanceStep>,
    pub handled: bool,
}

/// `GUI::GUICharGen::HandleMessage_UpdateHeroAppearanceMessage` (0x00738550), which the import page sends as a hero or a
/// save is picked: `CharGenCreature` cleared, then the picked save's looks put on creation's hero (`import`, given whether
/// the saves are listed again: `SaveLoadProxy::ImportHeroFromSave(hero, save, 1, refresh)` 0x006D1850 at 0x007385DE, the
/// looks alone, the saves listed again only where the message's third word (+0xC, `refresh_word`) is exactly 1,
/// `CMP [EAX+0xC],1; SETZ` at 0x007385C0). A failed import ends it unhandled
/// (`JNZ` at 0x007385E5 not taken, AL 0) with the token left cleared. Else the party's hero (`CCParty::GetHero` 0x0062F390
/// at 0x0073860B, `GetCreatureById` 0x005D58C0) is given to the paperdoll and published as `CharGenCreature`, and the
/// message is handled (`MOV AL,1` at 0x00738697).
///
/// Left, as the game cannot reach them:
/// - No hero creature after a done import (`JZ` at 0x0073862B, the token published as none): the import is done only
///   where `CCPlayer::CreateHeroFromChargen` (0x0069DF10) made the hero and the party names that very creature (`JZ` at
///   0x0069E060, `JNZ` at 0x0069E068, else it answers 0), and nothing between its answer and the read at 0x0073860B
///   deletes it. The steps so carry the world's hero as it stands after the import.
/// - No party on the client (`GetParty` 0x005D57C0 null without a player, 0x005D57C6): the answer is used untested at
///   0x0073860B, and the client holds its player throughout creation.
///
/// The token's name looked up for the clear (slot +0x18 at 0x007385A1) and its change noticed after the publication
/// (slot +0x14 at 0x00738684) are the token manager's bookkeeping: the host keeps the token as one value.
pub fn handle_message_update_hero_appearance_message(
    world: &mut crate::world::World,
    refresh_word: i32,
    import: impl FnOnce(&mut crate::world::World, bool) -> bool,
) -> UpdateHeroAppearance {
    let mut steps = vec![UpdateHeroAppearanceStep::ClearCharGenCreature];
    if !import(world, refresh_word == 1) {
        return UpdateHeroAppearance { steps, handled: false };
    }
    let hero = world.hero();
    steps.push(UpdateHeroAppearanceStep::RefreshPaperdoll(hero));
    steps.push(UpdateHeroAppearanceStep::SetCharGenCreature(hero));
    UpdateHeroAppearance { steps, handled: true }
}

/// One step of [`handle_message_import_hero_message`], in order, for the host to carry out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportHeroStep {
    /// The `CharGenCreature` token cleared (`TokenManager::ClearObject` 0x005C6710 at 0x00738717), before the import.
    ClearCharGenCreature,
    /// The screen's paperdoll given the imported hero without its preset reloaded (`GUIPaperdoll::Refresh(hero, 0, 1)`
    /// 0x007B8470 at 0x00738785): the head stays as the save brought it and the paper creature is made again.
    RefreshPaperdoll(u32),
    /// `CharGenCreature` registered as the imported hero (`TokenManager::RegisterToken` 0x00456540 at 0x007387B0).
    SetCharGenCreature(u32),
}

/// What [`handle_message_import_hero_message`] did: its steps and whether the message was handled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportHero {
    pub steps: Vec<ImportHeroStep>,
    pub handled: bool,
}

/// `GUI::GUICharGen::HandleMessage_ImportHeroMessage` (0x007386B0), which the import page sends as it is left with Import:
/// `CharGenCreature` cleared, then the picked save's whole hero put in creation's place (`import`:
/// `SaveLoadProxy::ImportHeroFromSave(hero, save, 0, 1)` 0x006D1850 at 0x00738744, not the looks alone, `PUSH 0x0` at
/// 0x00738740, and the saves always listed again, `PUSH 0x1` at 0x0073873E). A failed import (`JNZ` at 0x0073874B not
/// taken) ends it unhandled with the token left cleared. Else the party's hero (`CCParty::GetHero` 0x0062F390 at
/// 0x00738763, `GetCreatureById` 0x005D58C0) is given to the screen's paperdoll where it has one (+0x110, `JZ` at
/// 0x0073877E: `paperdoll`) and registered as `CharGenCreature`, and the message is handled (`MOV AL,1` at 0x0073883D).
///
/// Left:
/// - No hero creature after a done import (`JZ` at 0x00738774, unhandled): the game cannot reach it. The import is done
///   only where `CCPlayer::CreateHeroFromChargen` (0x0069DF10) made the hero and the party names that very creature
///   (`JZ` at 0x0069E060, `JNZ` at 0x0069E068, else it answers 0); the events it then raises are queued, not run
///   (`AddEventDeltaTime`, 0x0069E0F3), and nothing between its answer and the read at 0x00738763 deletes the hero. The
///   steps so carry the world's hero as it stands after the import.
/// - No party on the client (`GetParty` 0x005D57C0 null without a player, 0x005D57C6): the answer is used untested at
///   0x00738763, and the client holds its player throughout creation.
/// - The online telemetry ('GAME' 'PIMP' with the hero's name, `ForScript_SendOnlineTelemetry` 0x0047D4D0 at
///   0x0073880E, only with an `EclipseGame`, 0x007387C9) changes no game state.
/// - In game mode 0xB the hero's model is allowed to be built (hero +0x7B4 set at 0x00738836): the script world keeps
///   no such byte, its creatures' models may always be built (as in [`commit_head_morph`]).
///
/// The token's name looked up for the clear (slot +0x18 at 0x00738712) is the token manager's bookkeeping: the host keeps
/// the token as one value.
pub fn handle_message_import_hero_message(
    world: &mut crate::world::World,
    paperdoll: bool,
    import: impl FnOnce(&mut crate::world::World) -> bool,
) -> ImportHero {
    let mut steps = vec![ImportHeroStep::ClearCharGenCreature];
    if !import(world) {
        return ImportHero { steps, handled: false };
    }
    let hero = world.hero();
    if paperdoll {
        steps.push(ImportHeroStep::RefreshPaperdoll(hero));
    }
    steps.push(ImportHeroStep::SetCharGenCreature(hero));
    ImportHero { steps, handled: true }
}

/// `GUI::DragonAgeGUISystem::HandleMessage_SetSoundSetMessage` (0x0060B9C0): the voice page's pick. Unhandled (false,
/// 0x0060BA0C) where the scene is not the creation screen (the `GUICharGen` cast at 0x0060B9D8) or its paperdoll has no
/// creature (+0x110's +0x5C attribute, 0x0060B9F4). Else the paper creature is given the message's string (+4) whole,
/// an empty one too, through `ForScript_SetSoundSet(name, 0)` (0x006BD0E0 at 0x0060BA02), not as its default, and the
/// message is handled (0x0060BA07).
pub fn handle_message_set_sound_set(
    world: &mut crate::world::World,
    chargen_screen: bool,
    paper_creature: Option<u32>,
    name: &str,
) -> bool {
    let Some(creature) = paper_creature.filter(|_| chargen_screen) else {
        return false;
    };
    crate::world::creature::set_sound_set(world, creature, name, false);
    true
}

/// The probability the voice page's audition plays its entry at: the `FLD1` at 0x0060BA56.
pub const TEST_SOUND_SET_PROBABILITY: f32 = 1.0;

/// `GUI::DragonAgeGUISystem::HandleMessage_TestSoundSetMessage` (0x0060BA20): the voice page's audition. Unhandled (false,
/// 0x0060BA72) where the scene is not the creation screen (the `GUICharGen` cast at 0x0060BA38) or its paperdoll has no
/// creature (+0x110's +0x5C attribute, 0x0060BA54). Else the message's entry (+4, 0x0060BA62) is played on the paper creature
/// (`ECX` at 0x0060BA66) by `ForScript_PlaySoundSet` (0x006B5740) at [`TEST_SOUND_SET_PROBABILITY`], forced (the 1 at
/// 0x0060BA58), and the message is handled (0x0060BA6D).
pub fn handle_message_test_sound_set(
    world: &mut crate::world::World,
    chargen_screen: bool,
    paper_creature: Option<u32>,
    entry: i32,
) -> bool {
    let Some(creature) = paper_creature.filter(|_| chargen_screen) else {
        return false;
    };
    world.interface.sounds.push(crate::gui::sound::SoundRequest::SoundSet {
        creature,
        entry,
        probability: TEST_SOUND_SET_PROBABILITY,
        force: true,
    });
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
/// (`CommandCreateCreature::Execute` 0x007C0BF0). So a voice is at the listener ([`crate::audio::play_voice_emitter`]) where
/// its speaker is the paper creature; `paper_creature` is none where the paperdoll has no figure made, and no other model
/// has the byte.
pub fn paper_creature_voice_at_listener(speaker: Option<u32>, paper_creature: Option<u32>) -> bool {
    speaker.is_some() && speaker == paper_creature
}

/// script.ldf's `EVENT_TYPE_IMPORT_HERO`, which a whole import queues to the module (`CreateHeroFromChargen` 0x0069DF10
/// stores it at 0x0069E0C4).
pub const IMPORT_HERO: i32 = 0x35;

/// What a save gives `CreateHeroFromChargen`: whether it has the hero's record (`GetPlayerCharCharStruct` 0x00643420) and the
/// party's (`GetPartyListStruct` 0x00642F60), the two it must have.
pub struct SavedHero {
    pub has_hero: bool,
    pub has_party: bool,
}

/// `CCPlayer::CreateHeroFromChargen` (0x0069DF10, the body of `SaveLoadProxy::ImportHeroFromSave`'s import): a saved hero
/// put in place of the creation screen's, whole or for its looks alone.
/// - The save must have the hero's record and the party's (0x0069DF57, 0x0069DF70), else nothing is done.
/// - The hero is deleted where there is one (0x0069DF90), the pool and the party deleted and a new party made
///   (`DestroyParty` 0x0069DDA0, `CreateParty(-1)` 0x0069D200), and the hero made from the record (`CreateHero(-1, record,
///   NULL)` 0x0069D910, [`crate::game::party::player::create_hero`]: `load_hero` lays the template, the record's
///   ([`crate::game::party::player::hero_template`]), and the saved creature over the new one and answers whether that worked;
///   `CreateHero` deletes a hero that failed, and 0x0069DFCA tests what it answered).
/// - A party left with no member (`CCParty` 0x0062F9D0 at 0x0069DFC1: the record's follower state did not make the hero
///   one) gets the hero as one: its script player_core (0x0069DFCE, creature +0x26C) and `SetFollowerState(hero, ACTIVE)`
///   (0x0069E015); one still empty fails (0x0069E023). The world's hero counts as ACTIVE until a state is set, which the
///   exe's new party does not: a hero with no state set is the exe's empty party.
/// - The whole import (`appearance_only` false, 0x0069E02E) loads the save's party (`CCParty::LoadFromSave` 0x0062F320:
///   `load_party`, the plot manager and the inventory), then raises the hero's entry events (`RaiseEntryEvents`
///   0x0069DA70) and, where there is a module (0x0069E090), queues IMPORT_HERO to it from the hero through
///   `AddEventDeltaTime(0, 0, ..)` (0x0069E0F3: due now, waiting while the world is held); the looks alone do neither
///   (0x0069E073). The hero the party names must be the one made (0x0069E068), else false.
pub fn create_hero_from_chargen(
    world: &mut crate::world::World,
    saved: SavedHero,
    appearance_only: bool,
    load_hero: impl FnOnce(&mut crate::world::World, u32) -> bool,
    load_party: impl FnOnce(&mut crate::world::World),
) -> bool {
    if !saved.has_hero || !saved.has_party {
        return false;
    }
    let old = world.hero();
    if world.get(old).is_some() {
        world.destroy(old);
    }
    crate::game::party::player::destroy_party(world);
    world.create_party();
    let made = crate::game::party::player::create_hero(world, load_hero).is_some();
    let hero = world.hero();
    let joined = |w: &crate::world::World| {
        let set = w.get(hero).is_some_and(|h| h.state.contains_key("follower_state"));
        crate::game::party::membership::members(w)
            .into_iter()
            .any(|m| w.get(m).is_some() && (m != hero || set))
    };
    if !joined(world) {
        if made {
            if let Some(h) = world.get_mut(hero) {
                h.script = "player_core".into();
            }
            crate::game::party::membership::set_follower_state(world, hero, crate::game::party::membership::ACTIVE);
        }
        if !joined(world) {
            return false;
        }
    }
    if !appearance_only {
        load_party(world);
    }
    // The hero the party names (`CCParty::GetHero` 0x0062F390 as an object, 0x0069E057) must be the one made (0x0069E060,
    // 0x0069E068).
    if !made || world.hero() != hero || world.get(hero).is_none() {
        return false;
    }
    if appearance_only {
        return true;
    }
    crate::game::party::player::raise_entry_events(world, hero);
    // No module: no IMPORT_HERO (0x0069E090).
    let module = world.module();
    if world.get(module).is_none() {
        return true;
    }
    let mut event = crate::scripting::events::EventData::new(IMPORT_HERO);
    event.creator = hero;
    event.target = module;
    // `AIMaster::AddEventDeltaTime(0, 0, .., module, 10, event)` (0x0069E0F3): due now, behind the events due with it, and
    // waiting while the world is held.
    world.add_event_delta_time(module, 0, 0, event, None);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    /// 0x00739E5B / 0x00739E64: going forward (+4 is 1) with +8 at 0 begins the head over: the first preset loaded
    /// (0x00739E7A) and the Default row's camera copied (0x00739E99 on).
    #[test]
    fn char_gen_start_appearance_scene_going_forward_unseeded_begins_over() {
        let steps = handle_message_char_gen_start_appearance_scene_message(1, 0);
        assert!(steps.contains(&AppearanceSceneStep::BeginOver));
    }

    /// 0x00739E5E / 0x00739E68 / 0x00739E9D: any other +4 than 1, or any +8 but 0, loads no preset and copies no camera:
    /// the editor and the record stay as the page left them, and the sliders are still made again.
    #[test]
    fn char_gen_start_appearance_scene_otherwise_keeps_the_editor() {
        use AppearanceSceneStep::*;
        for (forward, seeded) in [(0, 0), (2, 0), (-1, 0), (1, 1), (1, -1), (0, 1)] {
            assert_eq!(
                handle_message_char_gen_start_appearance_scene_message(forward, seeded),
                [ResetHead, ClearPlayerCharMorph, MakeSliders],
                "{forward} {seeded}"
            );
        }
    }

    /// 0x00739E44 / 0x00739E4F before 0x00739E54: whichever page it begins, the head is reset and the save's head forgotten,
    /// before the words are read; the head is begun over after them (0x00739E7A), the sliders made last (0x0073A0B1).
    #[test]
    fn char_gen_start_appearance_scene_resets_the_head_first_whichever_it_is() {
        use AppearanceSceneStep::*;
        assert_eq!(
            handle_message_char_gen_start_appearance_scene_message(1, 0),
            [ResetHead, ClearPlayerCharMorph, BeginOver, MakeSliders]
        );
        let back = handle_message_char_gen_start_appearance_scene_message(0, 0);
        assert_eq!(&back[..2], [ResetHead, ClearPlayerCharMorph]);
    }

    /// 0x00736680: creation's start refreshes the paperdoll's creature first, then raises CHARGEN_START (0x2C) for the
    /// message's creature with its mode; without a paperdoll only the event.
    #[test]
    fn creations_start_refreshes_the_paperdoll_then_raises_chargen_start() {
        let w = crate::world::World::default();
        let module = w.module();
        let steps = handle_message_char_gen_start_message(&w, 42, 0, true);
        let e = module_event(module, CHARGEN_START, 42, 0);
        assert_eq!(
            steps,
            [
                CharGenStartStep::RefreshSourceCreature,
                CharGenStartStep::DeliverNow(e.clone())
            ]
        );
        assert_eq!(
            handle_message_char_gen_start_message(&w, 42, 0, false),
            [CharGenStartStep::DeliverNow(e)]
        );
        assert_eq!(CHARGEN_START, 0x2C);
    }

    /// 0x007366B9: with no module creation's start is raised on OBJECT_INVALID.
    #[test]
    fn creations_start_with_no_module_is_on_object_invalid() {
        let mut w = crate::world::World::default();
        let module = w.module();
        w.destroy(module);
        let steps = handle_message_char_gen_start_message(&w, 42, 0, false);
        let CharGenStartStep::DeliverNow(e) = &steps[0] else {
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

    /// 0x00736F00: a name given is the event's string 0, object 0 the message's creature, on the module, and that creature
    /// is made the party's hero after (0x00737025); the screen's name is left as it is.
    #[test]
    fn a_selected_name_is_raised_for_the_messages_creature_then_it_is_made_the_hero() {
        let w = crate::world::World::default();
        let module = w.module();
        let steps = handle_message_char_gen_select_name_message(&w, 42, "Ana");
        let mut e = crate::scripting::events::EventData::new(CHARGEN_NAME);
        e.creator = module;
        e.target = module;
        e.objects = vec![42];
        e.strings = vec!["Ana".into()];
        assert_eq!(steps, [SelectNameStep::DeliverNow(e), SelectNameStep::SetHero(42)]);
        assert_eq!(CHARGEN_NAME, 0x31);
    }

    /// 0x00736F64: an empty name becomes "Hero" (0x00B1B250), written back to the screen first, then raised.
    #[test]
    fn an_empty_name_is_hero_and_written_back_to_the_screen() {
        let steps = handle_message_char_gen_select_name_message(&crate::world::World::default(), 42, "");
        assert_eq!(steps[0], SelectNameStep::WriteTempCharName("Hero".into()));
        let SelectNameStep::DeliverNow(e) = &steps[1] else {
            panic!("{steps:?}")
        };
        assert_eq!(e.strings, ["Hero"]);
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

    /// A world with a hero at an appearance row, filed as a party member, whose sound set is not its default.
    fn world_with_hero(row: i32) -> (crate::world::World, u32) {
        let mut world = crate::world::World::default();
        let hero = world.create_hero();
        let h = world.get_mut(hero).unwrap();
        h.appearance = row;
        h.lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        h.strings.insert(crate::world::creature::SOUND_SET, "ss_other".into());
        h.strings
            .insert(crate::world::creature::DEFAULT_SOUND_SET, "ss_default".into());
        (world, hero)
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
            crate::audio::play_voice_emitter(Vec3::new(1.0, 2.0, 3.0), paper, Vec3::new(4.0, 5.0, 6.0)),
            Vec3::new(4.0, 5.0, 6.0)
        );
        assert!(!crate::audio::voice_follows_model(paper));
        let other = paper_creature_voice_at_listener(Some(8), Some(7));
        assert_eq!(
            crate::audio::play_voice_emitter(Vec3::new(1.0, 2.0, 3.0), other, Vec3::new(4.0, 5.0, 6.0)),
            Vec3::new(1.0, 2.0, 3.0 + crate::audio::VOICE_EMITTER_HEIGHT)
        );
        assert!(crate::audio::voice_follows_model(other));
    }

    /// Whether the hero was given its appearance again (LOD class 1, 0x006C1551) and whether as a changed one (its stuck
    /// projectiles removed, 0x006C15AA; its default sound set taken up again, 0x006BE021).
    fn reset_and_changed(world: &crate::world::World, hero: u32) -> (bool, bool) {
        let h = world.get(hero).unwrap();
        let reset = h.lod_class == crate::rendering::model_lod_level::LOD_CLASS_LEFT;
        let unstuck = world.unstuck.contains(&hero);
        let default_again = crate::world::creature::sound_set(world, hero) == "ss_default";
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
            &mut crate::scripting::functions::Functions::new(&mut world),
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
            &mut crate::scripting::functions::Functions::new(&mut world),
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
            &mut crate::scripting::functions::Functions::new(&mut world),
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
                &mut crate::scripting::functions::Functions::new(&mut world),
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
            &mut crate::scripting::functions::Functions::new(&mut world),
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
            &mut crate::scripting::functions::Functions::new(&mut world),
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
            &mut crate::scripting::functions::Functions::new(&mut world),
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
            &mut crate::scripting::functions::Functions::new(&mut world),
            true,
            || Some(vec![1]),
            None,
            Some(hero),
        );
        assert!(committed);
        assert_eq!(reset_and_changed(&world, hero), (true, false));
        assert_eq!(crate::world::creature::sound_set(&world, hero), "ss_other");
    }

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

    /// The head preset a file names is found in the race and gender's list, and the slider's value gives its name back
    /// (0x007B4210, 0x007BE490): out of range, nothing.
    #[test]
    fn the_preset_slider_and_its_name_agree() {
        let heads: Vec<String> = ["A", "B", "C"].map(String::from).to_vec();
        assert_eq!(preset_index(&heads, "B"), Some(1));
        assert_eq!(preset_index(&heads, "Z"), None);
        assert_eq!(preset_name(&heads, 1.0), "B");
        assert_eq!(preset_name(&heads, 7.0), "");
    }

    /// A hero for the writer's tests.
    fn written_hero() -> Hero {
        Hero {
            gender: 2,
            race: 3,
            class: 1,
            background: 4,
            name: "Tester".into(),
        }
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

    /// The preset's name is the list's entry at the slider's value with its fraction cut off, not rounded (the FPU set
    /// to chop at 0x007BFB34), and the written record carries that name as given.
    #[test]
    fn the_preset_slider_is_cut_to_a_whole_number_not_rounded() {
        let heads: Vec<String> = ["A", "B", "C"].map(String::from).to_vec();
        assert_eq!(preset_name(&heads, 1.6), "B");
        assert_eq!(preset_name(&heads, 0.5), "A");
        assert_eq!(preset_name(&heads, 1.5), "B");
        assert_eq!(preset_name(&heads, 2.99), "C");
        let name = preset_name(&heads, 1.6);
        let written = CharData::for_writing(
            Some(written_hero()),
            true,
            &Picks::default(),
            &PortraitRecord::default(),
            name,
        )
        .unwrap();
        assert_eq!(written.preset, "B");
    }

    /// The cut index is compared unsigned with the list's size (`JNC` at 0x007BFB6E): just below zero is still entry 0,
    /// -1 and below or the size and past it give the empty name, as does an empty list.
    #[test]
    fn a_preset_slider_outside_the_list_names_nothing() {
        let heads: Vec<String> = ["A", "B", "C"].map(String::from).to_vec();
        assert_eq!(preset_name(&heads, -0.7), "A");
        assert_eq!(preset_name(&heads, -1.0), "");
        assert_eq!(preset_name(&heads, -2.5), "");
        assert_eq!(preset_name(&heads, 3.0), "");
        assert_eq!(preset_name(&heads, 2.0), "C");
        assert_eq!(preset_name(&[], 0.0), "");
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

    /// A world whose party's hero is a creature of that name.
    fn world_with_named_hero(name: &str) -> crate::world::World {
        let (mut world, hero) = world_with_hero(1);
        world.get_mut(hero).unwrap().strings.insert("name", name.into());
        world
    }

    /// `CharGenSaveInfo` (0x007371C0) run on `world` for a game whose hero folder is `folder`, the folder's making
    /// answering `made`: the steps, the folder after, and the directories asked for.
    fn save_info(
        world: &crate::world::World,
        chargen_mode: bool,
        folder: Option<&str>,
        made: bool,
    ) -> (Vec<SaveInfoStep>, Option<String>, Vec<std::path::PathBuf>) {
        let mut folder = folder.map(str::to_owned);
        let mut asked = Vec::new();
        let steps = handle_message_char_gen_save_info_message(
            world,
            chargen_mode,
            &mut folder,
            std::path::Path::new("players"),
            || "Fresh".to_owned(),
            |path| {
                asked.push(path.to_path_buf());
                made
            },
        );
        (steps, folder, asked)
    }

    /// The path of the `WriteCharFile` step among `steps`.
    fn save_info_char_file(steps: &[SaveInfoStep]) -> Option<std::path::PathBuf> {
        steps.iter().find_map(|s| match s {
            SaveInfoStep::WriteCharFile(path) => path.clone(),
            _ => None,
        })
    }

    /// 0x007371C0: with no character-creation mode (the controller's slot 0xB null, `JZ` at 0x00737217) the jump passes
    /// everything: no scene, no folder named or made, no file.
    #[test]
    fn handle_message_char_gen_save_info_message_0x00737217_does_nothing_without_the_creation_mode() {
        let world = world_with_named_hero("Ana");
        let (steps, folder, asked) = save_info(&world, false, None, true);
        assert!(steps.is_empty());
        assert_eq!(folder, None);
        assert!(asked.is_empty());
    }

    /// 0x007371C0: scene 0x24 is shown before anything else (slot +0x34 at 0x0073722A) and closed after everything
    /// (slot +0x38 at 0x007373FD).
    #[test]
    fn handle_message_char_gen_save_info_message_0x0073722a_shows_the_saving_scene_first_and_closes_it_last() {
        let world = world_with_named_hero("Ana");
        let (steps, ..) = save_info(&world, true, Some("Ana"), true);
        assert_eq!(SAVE_INFO_SCENE, 0x24);
        assert_eq!(steps.first(), Some(&SaveInfoStep::ShowScene(0x24)));
        assert_eq!(steps.last(), Some(&SaveInfoStep::CloseScene(0x24)));
    }

    /// 0x007371C0 through `CreateCharacterFolder` (0x00645FC0 at 0x0073723E): a game with no hero folder takes the new
    /// name, one that has its folder keeps it, and `<players><folder>` is what is made, once.
    #[test]
    fn handle_message_char_gen_save_info_message_0x0073723e_names_and_makes_the_heros_folder() {
        let world = world_with_named_hero("Ana");
        let players = std::path::Path::new("players");
        let (_, folder, asked) = save_info(&world, true, None, true);
        assert_eq!(folder.as_deref(), Some("Fresh"));
        assert_eq!(asked, [players.join("Fresh")]);
        let (_, folder, asked) = save_info(&world, true, Some("Kept"), true);
        assert_eq!(folder.as_deref(), Some("Kept"));
        assert_eq!(asked, [players.join("Kept")]);
    }

    /// 0x007371C0: with the folder made (`JZ` at 0x00737245 not taken) the paperdoll refreshes its pictures
    /// (`RefreshPaperdoll` 0x00719490 at 0x00737249), once.
    #[test]
    fn handle_message_char_gen_save_info_message_0x00737249_refreshes_the_paperdoll_where_the_folder_was_made() {
        let world = world_with_named_hero("Ana");
        let (steps, ..) = save_info(&world, true, Some("Ana"), true);
        let refreshes = steps.iter().filter(|s| **s == SaveInfoStep::RefreshPaperdoll).count();
        assert_eq!(refreshes, 1);
    }

    /// 0x007371C0: with the folder not made (`JZ` at 0x00737245 taken) the pictures are skipped, and the file is
    /// written and the scene closed all the same (0x0073724E on has no test of the making).
    #[test]
    fn handle_message_char_gen_save_info_message_0x00737245_skips_only_the_pictures_where_the_folder_was_not_made() {
        let world = world_with_named_hero("Ana");
        let players = std::path::Path::new("players");
        let (steps, ..) = save_info(&world, true, Some("Ana"), false);
        assert_eq!(
            steps,
            [
                SaveInfoStep::ShowScene(0x24),
                SaveInfoStep::WriteCharFile(Some(players.join("Ana").join("Ana.chr"))),
                SaveInfoStep::CloseScene(0x24),
            ]
        );
    }

    /// 0x007371C0: the file is `<players><folder>\<hero's name>.chr` (0x007372D0 to 0x0073738B), the folder the save's,
    /// not the hero's name; a folder named in this call is the one the path has.
    #[test]
    fn handle_message_char_gen_save_info_message_0x0073739f_writes_the_file_named_by_the_hero_in_the_saves_folder() {
        let world = world_with_named_hero("Ana Maria");
        let players = std::path::Path::new("players");
        let (steps, ..) = save_info(&world, true, Some("AnaMaria1"), true);
        assert_eq!(
            save_info_char_file(&steps),
            Some(players.join("AnaMaria1").join("Ana Maria.chr"))
        );
        let (steps, ..) = save_info(&world, true, None, true);
        assert_eq!(
            save_info_char_file(&steps),
            Some(players.join("Fresh").join("Ana Maria.chr"))
        );
    }

    /// 0x007371C0: where the party's hero is no creature (`GetCreatureById` null, `JZ` at 0x0073726C) the file is named
    /// "Hero" (0x00B04D58).
    #[test]
    fn handle_message_char_gen_save_info_message_0x0073726c_names_the_file_hero_without_a_hero_creature() {
        let (mut world, hero) = world_with_hero(1);
        world.destroy(hero);
        assert!(world.get(world.hero()).is_none(), "the party's hero is no object");
        let (steps, ..) = save_info(&world, true, Some("Kept"), true);
        let players = std::path::Path::new("players");
        assert_eq!(save_info_char_file(&steps), Some(players.join("Kept").join("Hero.chr")));
    }

    /// 0x007371C0: a hero creature's name is used as it is (0x0073726E to 0x0073727B, no test of its length): an empty
    /// one gives `.chr` alone, not "Hero".
    #[test]
    fn handle_message_char_gen_save_info_message_0x0073727b_an_empty_name_is_not_replaced() {
        let world = world_with_named_hero("");
        let (steps, ..) = save_info(&world, true, Some("Kept"), true);
        let players = std::path::Path::new("players");
        assert_eq!(save_info_char_file(&steps), Some(players.join("Kept").join(".chr")));
    }

    /// 0x007371C0, the whole order: the scene shown (0x0073722A), the pictures (0x00737249), the file (0x0073739F), the
    /// scene closed (0x007373FD).
    #[test]
    fn handle_message_char_gen_save_info_message_0x007371c0_runs_its_steps_in_the_exes_order() {
        let world = world_with_named_hero("Ana");
        let players = std::path::Path::new("players");
        let (steps, ..) = save_info(&world, true, Some("Ana"), true);
        assert_eq!(
            steps,
            [
                SaveInfoStep::ShowScene(0x24),
                SaveInfoStep::RefreshPaperdoll,
                SaveInfoStep::WriteCharFile(Some(players.join("Ana").join("Ana.chr"))),
                SaveInfoStep::CloseScene(0x24),
            ]
        );
    }

    /// `HasSavedPlayerMorph` (0x007FEF20): with no hero record in the save (`GetPlayerCharCharStruct` 0x00643420 null,
    /// 0x007FEF3C) the answer is false.
    #[test]
    fn has_saved_player_morph_0x007fef3c_without_a_record_is_false() {
        assert!(!has_saved_player_morph(None));
    }

    /// `HasSavedPlayerMorph` (0x007FEF20): a record without the SavegamePlayerMorph field (0x4236, `GetStructFieldRef`
    /// null, JZ at 0x007FEF5C) answers false, whatever else the record holds.
    #[test]
    fn has_saved_player_morph_0x007fef5c_without_the_field_is_false() {
        let field: Option<&[u8]> = None;
        assert!(!has_saved_player_morph(field));
    }

    /// `HasSavedPlayerMorph` (0x007FEF20): a field there but empty (`GetListCount` 0x004DB2A0 gives 0, `SETNZ` at
    /// 0x007FEF69), as `ClearPlayerCharMorph` (0x007FEED0) leaves it, holds no head.
    #[test]
    fn has_saved_player_morph_0x007fef69_an_empty_field_is_false() {
        assert!(!has_saved_player_morph(Some(&[][..])));
    }

    /// `HasSavedPlayerMorph` (0x007FEF20): a field with any bytes answers true; only the count is tested (0x007FEF67),
    /// so one byte, or bytes that are no morph file, count as a head.
    #[test]
    fn has_saved_player_morph_0x007fef67_any_bytes_are_a_head() {
        assert!(has_saved_player_morph(Some(&[0u8][..])));
        assert!(has_saved_player_morph(Some(&b"not a morph"[..])));
        assert!(has_saved_player_morph(Some(&[7u8; 300][..])));
    }

    /// `Gff4::BlockRef::GetListCount` (0x004DB2A0) under `HasSavedPlayerMorph`: a field with no list block counts 0
    /// (`FindChild` 0x004D9DB0 false, `XOR EAX,EAX` at 0x004DB2D2), as does a block too short for its 4-byte count
    /// (`ReadUint32Checked` 0x00479A90, `JA` at 0x00479A9A), which decodes to no elements. Otherwise the count is the
    /// list's element count, nonzero for one element as for many.
    #[test]
    fn get_list_count_0x004db2a0_a_missing_or_short_list_counts_zero() {
        assert!(!has_saved_player_morph(None));
        assert!(!has_saved_player_morph(Some(&[][..])));
        assert!(has_saved_player_morph(Some(&[0u8][..])));
        assert!(has_saved_player_morph(Some(&[0u8; 4][..])));
    }

    /// `RebuildPaperCreature` (0x007356F0) over `HasSavedPlayerMorph` (0x007FEF20 at 0x00735716): an emptied field
    /// (`ClearPlayerCharMorph`) lets the paper creature be made again, and one holding a head keeps it.
    #[test]
    fn rebuild_paper_creature_0x00735716_follows_the_saved_morph_field() {
        let emptied: Vec<u8> = Vec::new();
        assert!(rebuild_paper_creature(true, true, || has_saved_player_morph(Some(
            &emptied
        ))));
        assert!(rebuild_paper_creature(true, true, || has_saved_player_morph(None)));
        let head = vec![1u8, 2, 3];
        assert!(!rebuild_paper_creature(true, true, || has_saved_player_morph(Some(
            &head
        ))));
    }

    /// `RebuildPaperCreature` (0x007356F0): the paper creature is made again only where the screen has a paperdoll and a
    /// creature and the save holds no head for the hero; the save is not asked without the other two (0x0073570C,
    /// 0x00735712 jump past the call at 0x00735716).
    #[test]
    fn rebuild_paper_creature_0x007356f0_is_refused_by_a_saved_head() {
        assert!(rebuild_paper_creature(true, true, || false));
        assert!(
            !rebuild_paper_creature(true, true, || true),
            "the save's head keeps the paper creature"
        );
        for (paperdoll, creature) in [(false, true), (true, false), (false, false)] {
            assert!(!rebuild_paper_creature(paperdoll, creature, || panic!(
                "the save is not asked"
            )));
        }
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

    /// 0x007FCD90: the event is ASSIGN_ATTRIBUTES (`[event+0x20] = 0x32`, 0x007FCE0C).
    #[test]
    fn an_attribute_assignment_raises_assign_attributes() {
        let e = AssignAttribute::parse(&["130", "1", "3"]).handle_message(9);
        assert_eq!(e.kind, crate::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES);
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

    fn voice_event(steps: &[AppearanceAndSoundSetStep]) -> &crate::scripting::events::EventData {
        match steps.first() {
            Some(AppearanceAndSoundSetStep::DeliverNow(e)) => e,
            other => panic!("the first step is not the event: {other:?}"),
        }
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

    /// 0x00736E10: with a paperdoll (+0x110, 0x00736ECB) the event is followed by the portrait's save (0x00736ECF) and
    /// then the head's commit (0x00736EDA); with none the event is the only step.
    #[test]
    fn the_voice_choice_saves_the_portrait_then_commits_the_head_with_a_paperdoll() {
        let w = crate::world::World::default();
        let m = SelectAppearanceAndSoundSet::parse(&["130", "0", "pc_f_a"]);
        let steps = handle_message_char_gen_select_appearance_and_sound_set(&w, &m, true);
        assert_eq!(steps.len(), 3);
        assert_eq!(
            steps[1..],
            [
                AppearanceAndSoundSetStep::SavePortraitSettingsToPlayerChar,
                AppearanceAndSoundSetStep::CommitHeadMorph
            ]
        );
        let alone = handle_message_char_gen_select_appearance_and_sound_set(&w, &m, false);
        assert_eq!(alone.len(), 1);
        assert!(matches!(alone[0], AppearanceAndSoundSetStep::DeliverNow(_)));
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
        w.restore_plot("plot", [1, 0, 0, 0]);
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
        assert!(w.plots_stored().is_empty(), "a new party's plot manager");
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

    fn default_set(w: &crate::world::World, creature: u32) -> Option<String> {
        w.get(creature)
            .and_then(|x| x.strings.get(crate::world::creature::DEFAULT_SOUND_SET).cloned())
    }

    /// Off the creation screen (the GUICharGen cast fails, 0x0060B9E2) the message is unhandled and no set changes.
    #[test]
    fn set_sound_set_off_the_creation_screen_is_unhandled() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        assert!(!handle_message_set_sound_set(&mut w, false, Some(hero), "voice"));
        assert_eq!(crate::world::creature::sound_set(&w, hero), "");
        assert!(w.sound_set_loads.is_empty());
    }

    /// With no paper creature (0x0060B9F4) the message is unhandled.
    #[test]
    fn set_sound_set_with_no_paper_creature_is_unhandled() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        assert!(!handle_message_set_sound_set(&mut w, true, None, "voice"));
        assert_eq!(crate::world::creature::sound_set(&w, hero), "");
        assert!(w.sound_set_loads.is_empty());
    }

    /// The paper creature gets the set, not as its default (`ForScript_SetSoundSet(name, 0)` at 0x0060BA02), and the
    /// set's project is loaded.
    #[test]
    fn set_sound_set_gives_the_paper_creature_the_set_not_as_default() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        crate::world::creature::set_sound_set(&mut w, hero, "old", true);
        w.sound_set_loads.clear();
        assert!(handle_message_set_sound_set(&mut w, true, Some(hero), "voice"));
        assert_eq!(crate::world::creature::sound_set(&w, hero), "voice");
        assert_eq!(default_set(&w, hero).as_deref(), Some("old"));
        assert_eq!(w.sound_set_loads, [(hero, "voice".to_owned())]);
    }

    /// The message's string goes through as given, an empty one too: it replaces the set, and loads nothing (0x006BD173).
    #[test]
    fn set_sound_set_passes_an_empty_name() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        crate::world::creature::set_sound_set(&mut w, hero, "voice", false);
        w.sound_set_loads.clear();
        assert!(handle_message_set_sound_set(&mut w, true, Some(hero), ""));
        assert_eq!(crate::world::creature::sound_set(&w, hero), "");
        assert!(w.sound_set_loads.is_empty());
    }

    /// The message is handled (0x0060BA07) even when the name is the creature's set already, which SetSoundSet skips.
    #[test]
    fn set_sound_set_of_the_same_set_is_still_handled() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        crate::world::creature::set_sound_set(&mut w, hero, "voice", false);
        w.sound_set_loads.clear();
        assert!(handle_message_set_sound_set(&mut w, true, Some(hero), "voice"));
        assert_eq!(crate::world::creature::sound_set(&w, hero), "voice");
        assert!(w.sound_set_loads.is_empty(), "an equal name loads nothing again");
    }

    /// The audition plays only on the creation screen's paper creature (0x0060BA38, 0x0060BA54): elsewhere, or with none,
    /// the message is unhandled and nothing plays.
    #[test]
    fn test_sound_set_0x0060ba20_needs_the_creation_screen_and_its_paper_creature() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        assert!(!handle_message_test_sound_set(&mut w, false, Some(hero), 3));
        assert!(!handle_message_test_sound_set(&mut w, true, None, 3));
        assert!(w.interface.sounds.is_empty());
    }

    /// The paper creature plays the message's entry at probability 1, forced (0x0060BA56, 0x0060BA58), and the message is
    /// handled.
    #[test]
    fn test_sound_set_0x0060ba20_plays_the_entry_on_the_paper_creature_forced() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        assert!(handle_message_test_sound_set(&mut w, true, Some(hero), 7));
        assert_eq!(
            w.interface.sounds,
            [crate::gui::sound::SoundRequest::SoundSet {
                creature: hero,
                entry: 7,
                probability: 1.0,
                force: true,
            }]
        );
    }

    fn saved() -> SavedHero {
        SavedHero {
            has_hero: true,
            has_party: true,
        }
    }

    /// A whole import (`CreateHeroFromChargen` 0x0069DF10, 0x0069E02E not taken) puts the saved hero in creation's place
    /// with its party's save loaded, and tells the module: ENTER and IMPORT_HERO (0x0069E0F3) from the new hero.
    #[test]
    fn a_whole_import_replaces_the_hero_and_tells_the_module() {
        let mut w = crate::world::World::default();
        let old = w.hero();
        let mut party_loaded = false;
        let made = create_hero_from_chargen(&mut w, saved(), false, |_, _| true, |_| party_loaded = true);
        assert!(made);
        assert_ne!(w.hero(), old);
        assert!(w.get(old).is_none());
        assert!(party_loaded, "CCParty::LoadFromSave");
        assert!(w.has_queued(IMPORT_HERO) && w.has_queued(8));
    }

    /// The looks alone (0x0069E073 taken) replace the hero but load no party and tell the module nothing.
    #[test]
    fn the_looks_alone_load_no_party_and_raise_nothing() {
        let mut w = crate::world::World::default();
        let mut party_loaded = false;
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |_, _| true,
            |_| party_loaded = true
        ));
        assert!(!party_loaded);
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(8));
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

    /// `CCPlayer::CreateParty` (0x0069D200): the plot manager made afresh (`EnsurePlotManager` 0x0062EBC0 at 0x0069D26A) keeps
    /// none of the replaced party's flags, and flags restored after it stay.
    #[test]
    fn create_party_0x0069d200_makes_a_fresh_plot_manager() {
        let mut w = crate::world::World::default();
        w.restore_plot("old_plot", [3, 0, 0, 0]);
        reset_for_char_gen(&mut w, |_, _| true);
        assert!(w.plots_stored().is_empty());
        w.restore_plot("new_plot", [1, 0, 0, 0]);
        assert_eq!(w.plots_stored(), [("new_plot".to_owned(), [1, 0, 0, 0])]);
    }

    /// `CCPlayer::CreateParty` (0x0069D200): MapZoom 1.0 (FLD1 at 0x0069D26F) and LegendVisible false (push 0 at 0x0069D289).
    #[test]
    fn create_party_0x0069d200_resets_the_map_zoom_and_legend() {
        let mut w = crate::world::World::default();
        w.map_zoom = 0.25;
        w.legend_visible = true;
        reset_for_char_gen(&mut w, |_, _| true);
        assert_eq!(w.map_zoom, 1.0);
        assert!(!w.legend_visible);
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

    /// `CCParty::GetHero` (0x0062F390) after `CreateHeroFromChargen` (0x0069DF10) put a new hero in: the new one, not the old.
    #[test]
    fn get_hero_0x0062f390_answers_the_hero_last_put_in() {
        let mut w = crate::world::World::default();
        let old = w.hero();
        let mut made = crate::scripting::value::OBJECT_INVALID;
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |_, hero| {
                made = hero;
                true
            },
            |_| {}
        ));
        assert_ne!(made, old);
        assert_eq!(w.hero(), made);
    }

    /// script.ldf's `EVENT_TYPE_ENTER`, which `RaiseEntryEvents` (0x0069DA70) queues to the module.
    const ENTER_EVENT: i32 = 8;
    /// script.ldf's `FOLLOWER_STATE_ACTIVE` and `FOLLOWER_STATE_AVAILABLE`.
    const STATE_ACTIVE: i32 = 1;
    const STATE_AVAILABLE: i32 = 2;

    /// `CreateHeroFromChargen` (0x0069DF10): a save without the hero's record (0x0069DF57) answers false and changes
    /// nothing: the old hero and party stay, no hero is made.
    #[test]
    fn create_hero_from_chargen_0x0069df57_without_the_hero_record_changes_nothing() {
        let mut w = crate::world::World::default();
        let (old, party) = (w.hero(), w.party());
        let mut asked = false;
        let no_hero = SavedHero {
            has_hero: false,
            has_party: true,
        };
        assert!(!create_hero_from_chargen(
            &mut w,
            no_hero,
            false,
            |_, _| {
                asked = true;
                true
            },
            |_| {}
        ));
        assert!(!asked, "no hero made");
        assert_eq!((w.hero(), w.party()), (old, party));
        assert!(w.get(old).is_some() && w.get(party).is_some());
        assert!(!w.has_queued(IMPORT_HERO));
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a save without the party's record (0x0069DF70) answers false and changes nothing.
    #[test]
    fn create_hero_from_chargen_0x0069df70_without_the_party_record_changes_nothing() {
        let mut w = crate::world::World::default();
        let (old, party) = (w.hero(), w.party());
        let no_party = SavedHero {
            has_hero: true,
            has_party: false,
        };
        assert!(!create_hero_from_chargen(&mut w, no_party, false, |_, _| true, |_| {}));
        assert_eq!((w.hero(), w.party()), (old, party));
        assert!(w.get(old).is_some() && w.get(party).is_some());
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

    /// `CreateHeroFromChargen` (0x0069DF10): a hero whose making failed answers false (0x0069E060), with no party load and
    /// no events.
    #[test]
    fn create_hero_from_chargen_0x0069e060_a_failed_hero_fails_the_import() {
        let mut w = crate::world::World::default();
        let mut party_loaded = false;
        assert!(!create_hero_from_chargen(
            &mut w,
            saved(),
            false,
            |_, _| false,
            |_| party_loaded = true
        ));
        assert!(!party_loaded, "an empty party fails at 0x0069E023, before the load");
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER_EVENT));
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a hero the record leaves out of the party (0x0069DFC8 not taken) gets
    /// player_core (0x0069DFEB) and ACTIVE (0x0069E015), joining the party.
    #[test]
    fn create_hero_from_chargen_0x0069e015_a_hero_left_out_joins_as_player_core() {
        let mut w = crate::world::World::default();
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |w, h| {
                crate::game::party::membership::restore_follower_state(w, h, STATE_AVAILABLE);
                w.get_mut(h).unwrap().script = "other".into();
                true
            },
            |_| {}
        ));
        let hero = w.hero();
        assert_eq!(crate::game::party::membership::members(&w), [hero]);
        assert_eq!(w.get(hero).unwrap().script, "player_core");
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a hero the record makes a member (0x0069DFC8 taken) keeps its own script.
    #[test]
    fn create_hero_from_chargen_0x0069dfc8_a_member_keeps_its_script() {
        let mut w = crate::world::World::default();
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            true,
            |w, h| {
                crate::game::party::membership::restore_follower_state(w, h, STATE_ACTIVE);
                w.get_mut(h).unwrap().script = "other".into();
                true
            },
            |_| {}
        ));
        let hero = w.hero();
        assert_eq!(crate::game::party::membership::members(&w), [hero]);
        assert_eq!(w.get(hero).unwrap().script, "other");
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a whole import loads the save's party (`LoadFromSave` 0x0069E03B); the looks
    /// alone do not (0x0069E02E).
    #[test]
    fn create_hero_from_chargen_0x0069e02e_only_a_whole_import_loads_the_party() {
        for (appearance_only, loads) in [(false, true), (true, false)] {
            let mut w = crate::world::World::default();
            let mut party_loaded = false;
            assert!(create_hero_from_chargen(
                &mut w,
                saved(),
                appearance_only,
                |_, _| true,
                |_| party_loaded = true
            ));
            assert_eq!(party_loaded, loads);
        }
    }

    /// `CreateHeroFromChargen` (0x0069DF10): a whole import raises ENTER to the module from the new hero
    /// (`RaiseEntryEvents` 0x0069E07C) and queues IMPORT_HERO to the module from the hero (0x0069E0C4, 0x0069E0D6).
    #[test]
    fn create_hero_from_chargen_0x0069e0f3_queues_enter_and_import_hero_to_the_module() {
        let mut w = crate::world::World::default();
        w.truncate_queue(0);
        assert!(create_hero_from_chargen(&mut w, saved(), false, |_, _| true, |_| {}));
        let (hero, module) = (w.hero(), w.module());
        let waiting: Vec<_> = w
            .pending_events()
            .into_iter()
            .map(|(to, q)| (to, q.event.kind, q.event.creator, q.event.target))
            .collect();
        assert_eq!(
            waiting,
            [(module, ENTER_EVENT, hero, module), (module, IMPORT_HERO, hero, module)]
        );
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
        let (_, first) = w.next_due_to().unwrap();
        assert_eq!(first.event.kind, 1, "the event queued earlier, not held");
        assert!(
            w.next_due_to().is_none(),
            "ENTER and IMPORT_HERO wait while the world is held"
        );
        w.set_held(false);
        assert_eq!(w.next_due_to().unwrap().1.event.kind, ENTER_EVENT);
        assert_eq!(w.next_due_to().unwrap().1.event.kind, IMPORT_HERO);
    }

    /// `CreateHeroFromChargen` (0x0069DF10): with no module (0x0069E090 taken) no IMPORT_HERO is queued, and the import
    /// still answers true.
    #[test]
    fn create_hero_from_chargen_0x0069e090_without_a_module_queues_no_import_hero() {
        let mut w = crate::world::World::default();
        let module = w.module();
        w.destroy(module);
        w.truncate_queue(0);
        assert!(create_hero_from_chargen(&mut w, saved(), false, |_, _| true, |_| {}));
        assert!(!w.has_queued(IMPORT_HERO));
    }

    /// `CreateHeroFromChargen` (0x0069DF10): the looks alone (0x0069E073) raise nothing and answer true.
    #[test]
    fn create_hero_from_chargen_0x0069e073_the_looks_alone_raise_nothing() {
        let mut w = crate::world::World::default();
        w.truncate_queue(0);
        assert!(create_hero_from_chargen(&mut w, saved(), true, |_, _| true, |_| {}));
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER_EVENT));
    }

    /// `CreateHeroFromChargen` (0x0069DF10): the party's hero as an object (0x0069E057) must be the hero made (0x0069E066);
    /// one gone by then fails the import, with no events.
    #[test]
    fn create_hero_from_chargen_0x0069e066_the_partys_hero_must_be_the_one_made() {
        let mut w = crate::world::World::default();
        w.truncate_queue(0);
        assert!(!create_hero_from_chargen(
            &mut w,
            saved(),
            false,
            |_, _| true,
            |w| {
                let h = w.hero();
                w.destroy(h);
            }
        ));
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER_EVENT));
    }

    /// `ResetForCharGen` (0x0069E120): `ResetPlayTime` (0x0069E124) puts the play time back to 0, whatever was played.
    #[test]
    fn reset_for_char_gen_0x0069e124_resets_the_play_time() {
        let mut w = crate::world::World::default();
        w.tick(30.0);
        assert!(w.play_time() as i32 > 0);
        reset_for_char_gen(&mut w, |_, _| true);
        assert_eq!(w.play_time() as i32, 0);
    }

    /// `ResetForCharGen` (0x0069E120): the party's hero is deleted (0x0069E14B) and a new one made in its place.
    #[test]
    fn reset_for_char_gen_0x0069e14b_deletes_the_old_hero() {
        let mut w = crate::world::World::default();
        let old = w.hero();
        let hero = reset_for_char_gen(&mut w, |_, _| true);
        assert!(w.get(old).is_none());
        assert_ne!(hero, old);
    }

    /// `ResetForCharGen` (0x0069E120): with no hero creature (0x0069E141 taken) the party and the hero are still made afresh.
    #[test]
    fn reset_for_char_gen_0x0069e141_without_a_hero_still_makes_party_and_hero() {
        let mut w = crate::world::World::default();
        let (old, party) = (w.hero(), w.party());
        w.destroy(old);
        let hero = reset_for_char_gen(&mut w, |_, _| true);
        assert!(w.get(hero).is_some() && w.is_hero(hero));
        assert_eq!(w.hero(), hero);
        assert_ne!(w.party(), party);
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

    /// `ResetForCharGen` (0x0069E120): `CreateParty(-1)` (0x0069E158) makes a new party: empty purse, no plots, map zoom 1,
    /// no legend.
    #[test]
    fn reset_for_char_gen_0x0069e158_makes_a_new_party() {
        let mut w = crate::world::World::default();
        let party = w.party();
        w.get_mut(party).unwrap().state.insert("money", 250);
        w.restore_plot("plot", [1, 0, 0, 0]);
        w.map_zoom = 0.5;
        w.legend_visible = true;
        let hero = reset_for_char_gen(&mut w, |_, _| true);
        let new = w.party();
        assert_ne!(new, party);
        assert!(
            w.get(new)
                .is_some_and(|p| p.kind == crate::world::state::object::ObjectType::Party)
        );
        assert_eq!(w.money(hero), 0);
        assert!(w.plots_stored().is_empty());
        assert_eq!((w.map_zoom, w.legend_visible), (1.0, false));
    }

    /// `ResetForCharGen` (0x0069E120): `LoadFromSavegame(NULL)` (0x0069E161) makes a fresh hero with its template laid
    /// over it: the party's hero, its only member, CharType 1.
    #[test]
    fn reset_for_char_gen_0x0069e161_makes_a_fresh_hero_with_its_template() {
        let mut w = crate::world::World::default();
        let mut laid_on = None;
        let hero = reset_for_char_gen(&mut w, |_, h| {
            laid_on = Some(h);
            true
        });
        assert_eq!(laid_on, Some(hero));
        assert_eq!(w.hero(), hero);
        assert_eq!(crate::game::party::membership::members(&w), [hero]);
        assert!(w.is_hero(hero));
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

    /// `ResetForCharGen` (0x0069E120): where the template's load fails, `CreateHero` deletes the hero (0x0069DA38), so
    /// `LoadFromSavegame` fails (0x0069DD41) and no ENTER is raised.
    #[test]
    fn reset_for_char_gen_0x0069dd41_no_hero_left_raises_nothing() {
        let mut w = crate::world::World::default();
        w.truncate_queue(0);
        let hero = reset_for_char_gen(&mut w, |_, _| false);
        assert!(w.get(hero).is_none());
        assert!(!w.has_queued(ENTER_EVENT));
    }

    /// `CCParty::LoadFromSave` (0x0062F320) with no party block (0x0062F32E taken) loads neither the plot manager nor the
    /// inventory: the import refuses such a save before the party's load is reached.
    #[test]
    fn load_from_save_0x0062f320_without_the_party_block_loads_nothing() {
        let mut w = crate::world::World::default();
        let no_party = SavedHero {
            has_hero: true,
            has_party: false,
        };
        let mut party_loaded = false;
        assert!(!create_hero_from_chargen(
            &mut w,
            no_party,
            false,
            |_, _| true,
            |_| party_loaded = true
        ));
        assert!(!party_loaded);
    }

    /// `CCParty::LoadFromSave` (0x0062F320): the plot manager the new party makes afresh (`EnsurePlotManager` 0x0062EBC0) takes
    /// the save's stored flags (`PlotManager::Load` 0x0075E300); none of the replaced party's plots stay.
    #[test]
    fn load_from_save_0x0062f320_loads_the_plot_manager_into_the_new_party() {
        let mut w = crate::world::World::default();
        w.restore_plot("old_plot", [1, 0, 0, 0]);
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            false,
            |_, _| true,
            |w| w.restore_plot("saved_plot", [5, 0, 0, 0])
        ));
        assert_eq!(w.plots_stored(), [("saved_plot".to_owned(), [5, 0, 0, 0])]);
    }

    /// `CCParty::LoadFromSave` (0x0062F320): the inventory (slot 0x70, 0x0062F378) loads into the new party whether or not the
    /// plot manager's struct was there, and the replaced party's recipes are gone.
    #[test]
    fn load_from_save_0x0062f320_loads_the_inventory_without_a_plot_manager() {
        let mut w = crate::world::World::default();
        let old_party = w.party();
        w.recipes.push(7);
        let mut loaded_into = crate::scripting::value::OBJECT_INVALID;
        assert!(create_hero_from_chargen(
            &mut w,
            saved(),
            false,
            |_, _| true,
            |w| {
                loaded_into = w.party();
                w.recipes.push(3);
            }
        ));
        assert_ne!(loaded_into, old_party);
        assert_eq!(loaded_into, w.party());
        assert_eq!(w.recipes, [3]);
        assert!(w.plots_stored().is_empty());
    }

    /// A save without the hero's record or the party's (0x0069DF57, 0x0069DF70) changes nothing; a hero whose record
    /// cannot be laid over fails the import (0x0069E060).
    #[test]
    fn an_import_without_its_records_or_its_hero_fails() {
        let mut w = crate::world::World::default();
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

    fn seeded_file(name: &str, race: u32) -> CharFields {
        CharFields {
            gender: 1,
            race,
            class: 2,
            background: 3,
            name: name.into(),
            attributes: vec![(1, 4), (2, 5)],
            abilities: vec![10, 11],
            portrait: vec![0.5, 1.0],
            filename: format!("{name}.chr"),
        }
    }

    /// The load with each listed file's read result given in the list's order.
    fn load_seeded(
        seeded: &mut Vec<CharData>,
        screen_paperdoll: bool,
        files: impl IntoIterator<Item = Option<CharFields>>,
    ) -> bool {
        let files: Vec<Option<CharFields>> = files.into_iter().collect();
        let names: Vec<String> = (0..files.len()).map(|i| i.to_string()).collect();
        handle_message_load_seeded_characters(seeded, screen_paperdoll, &names, |name| {
            files[name.parse::<usize>().unwrap()].clone()
        })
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

/// Contracts of a new game's reset and of the hero's import in character creation, through core's public API alone.
///
/// Each test is named for the exe function it pins and cites the instruction that sets the rule. The creation screen's
/// messages (`CharGenResetCreature` 0x00738410, `UpdateHeroAppearance` 0x00738550, `ImportHero` 0x007386B0) are pinned
/// through their handlers' steps and answers, and what they call at the handler's call.
#[cfg(test)]
mod chargen_tests {
    use crate::game::party::membership::members as party_members;
    use crate::game::party::membership::restore_follower_state;
    use crate::game_modes::chargen::{IMPORT_HERO, SavedHero, create_hero_from_chargen, reset_for_char_gen};
    use crate::gui::views::{HeroEntry, SaveView};
    use crate::math::Vec3;
    use crate::scripting::commands::{GET_BACKGROUND_DEFAULTS_INDEX, START_CHAR_GEN};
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
        restore_follower_state(&mut w, follower, 1);
        let aoe = w.add(ObjectType::AreaOfEffect, "aura", "", 1, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe.as_mut().unwrap().owner = follower;
        let party = w.party();
        w.get_mut(party).unwrap().state.insert("money", 250);
        w.restore_plot("plot", [1, 0, 0, 0]);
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
        assert!(w.plots_stored().is_empty(), "a new party's plot manager");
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
        crate::game_modes::chargen::handle_message_char_gen_reset_creature_message(&mut w, |_, _| true);
        let hero = w.hero();
        assert_ne!(hero, old);
        assert!(w.get(hero).is_some_and(|h| h.kind == ObjectType::Creature));
        assert!(w.get(old).is_none());
    }

    /// `CharGenResetCreature` (0x00738410): `CharGenCreature` is cleared first (`ClearObject` at 0x00738466), before the
    /// paperdoll's refresh (0x007384C4) and the token's publication (0x00738510).
    #[test]
    fn char_gen_reset_creature_0x00738466_clears_the_token_first() {
        use crate::game_modes::chargen::{ResetCreatureStep, handle_message_char_gen_reset_creature_message};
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
        crate::game_modes::chargen::handle_message_char_gen_reset_creature_message(&mut w, |_, h| {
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
        use crate::game_modes::chargen::{ResetCreatureStep, handle_message_char_gen_reset_creature_message};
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
        use crate::game_modes::chargen::{UpdateHeroAppearanceStep, handle_message_update_hero_appearance_message};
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
        use crate::game_modes::chargen::handle_message_update_hero_appearance_message;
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
        use crate::game_modes::chargen::{UpdateHeroAppearanceStep, handle_message_update_hero_appearance_message};
        let mut w = World::default();
        let update = handle_message_update_hero_appearance_message(&mut w, 1, |_, _| false);
        assert!(!update.handled);
        assert_eq!(update.steps, [UpdateHeroAppearanceStep::ClearCharGenCreature]);
    }

    /// `UpdateHeroAppearance` (0x00738550): after a done import the paperdoll is refreshed with the party's hero as the
    /// import left it (`CCParty::GetHero` at 0x0073860B, `Refresh(hero, 0, 1)` at 0x00738624), not the hero there before.
    #[test]
    fn update_hero_appearance_0x00738624_refreshes_the_paperdoll_with_the_imported_hero() {
        use crate::game_modes::chargen::{UpdateHeroAppearanceStep, handle_message_update_hero_appearance_message};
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
        use crate::game_modes::chargen::{UpdateHeroAppearanceStep, handle_message_update_hero_appearance_message};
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
        use crate::game_modes::chargen::handle_message_update_hero_appearance_message;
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
        use crate::game_modes::chargen::{UpdateHeroAppearanceStep, handle_message_update_hero_appearance_message};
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
        use crate::game_modes::chargen::{ImportHeroStep, handle_message_import_hero_message};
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
        use crate::game_modes::chargen::{ImportHeroStep, handle_message_import_hero_message};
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
        use crate::game_modes::chargen::{ImportHeroStep, handle_message_import_hero_message};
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
        use crate::game_modes::chargen::{ImportHeroStep, handle_message_import_hero_message};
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
        use crate::game_modes::chargen::{ImportHeroStep, handle_message_import_hero_message};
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
        use crate::game_modes::chargen::{ImportHeroStep, handle_message_import_hero_message};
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
        use crate::game_modes::chargen::handle_message_import_hero_message;
        let mut w = World::default();
        assert!(handle_message_import_hero_message(&mut w, true, |_| true).handled);
    }

    /// `CharGenResetCreature` (0x00738410) gives the new hero to the paperdoll with its preset reloaded
    /// (`GUIPaperdoll::Refresh(hero, 1, 1)` 0x007B8470 at 0x007384C4): the slider is put at 0 (`FLDZ` at 0x007B84DD), so
    /// the head preset loaded is the list's first entry, whichever entry the slider stood on before.
    #[test]
    fn char_gen_reset_creature_0x007384c4_reloads_the_first_preset() {
        let heads = ["A".to_owned(), "B".to_owned(), "C".to_owned()];
        assert_eq!(crate::game_modes::chargen::preset_name(&heads, 2.0), "C");
        assert_eq!(crate::game_modes::chargen::preset_name(&heads, 0.0), "A");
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
                restore_follower_state(w, hero, AVAILABLE);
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

    use crate::game_modes::chargen::{
        CHAR_GEN_END_HERO_EXIT, CHAR_GEN_END_TELEMETRY_GROUP, CHAR_GEN_END_TELEMETRY_KIND,
        CHAR_GEN_END_TELEMETRY_VALUE, CharGenEnd, CharGenEndStep as End, handle_message_char_gen_end_message as end,
    };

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
