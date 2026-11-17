//! `GUI::GUICharGen`: the messages of the character generator's own screens.

use crate::game_modes::chargen::CHARGEN_NAME;
use crate::game_modes::chargen::CHARGEN_START;
use crate::game_modes::chargen::CHARGEN_VOICE;
use crate::game_modes::chargen::cc_player::reset_for_char_gen;
use crate::game_modes::chargen::gui_char_gen_base::creature_and_two;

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

/// An event of `kind` from `module` to it, object 0 `creature` and int 0 `int`: the shape these handlers share.
pub(super) fn module_event(module: u32, kind: i32, creature: u32, int: i32) -> crate::scripting::events::EventData {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_modes::chargen::Picks;
    use crate::game_modes::chargen::gui_paperdoll::CharData;
    use crate::game_modes::chargen::gui_paperdoll::PortraitRecord;
    use crate::game_modes::chargen::gui_paperdoll::preset_index;
    use crate::game_modes::chargen::tests_support::world_with_hero;
    use crate::game_modes::chargen::tests_support::written_hero;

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
}
