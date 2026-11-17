//! The script functions of the interface, by their numbers in script.ldf.

use super::sound::SOUNDS;
use super::{
    BracketEntry, FloatyRequest, GUI_HIGHLIGHTS, GameMode, Invoke, PHYSICS_DISABLED, Popup, ScoreboardEntry,
    may_autosave,
};
use crate::scripting::commands::{
    ACTIVATE_SOUND_BY_TAG, ADD_GENERAL_SCOREBOARD_ENTRY, BEGIN_SLIDESHOW, BEGIN_TRAINING_STEP, BUY_DOWNLOAD,
    CHAR_GEN_CLEAR_ABILITY_LIST, CLOSE_PRIMARY_WORLD_MAP, CLOSE_QUEST_GROUP, CREATE_POOL, DEBUG_CONSOLE_COMMAND,
    DEBUG_SEND_RAW_INPUT_EVENT, DEBUG_SET_CURSOR_POSITION, DEBUG_SPAWN_SCRIPT_DEBUGGER, DISPLAY_FLOATY_MESSAGE,
    DISPLAY_PORTRAIT_MESSAGE, DISPLAY_STATUS_MESSAGE, DO_AUTO_SAVE, ENABLE_WEAPON_TRAIL, FB_SET_EFFECT_ENABLED,
    FB_SET_EFFECT_RESOURCE, GET_ACHIEVEMENT_COUNT_BY_ID, GET_AUTO_LEVEL_UP, GET_AUTO_PAUSE_COMBAT_STATUS,
    GET_CAN_LEVEL_UP, GET_DEBUG_HELPERS_ENABLED, GET_GAME_PLOT_ASSIST, GET_GRAPHICS_DETAIL_LEVEL, GET_HAS_ACHIEVEMENT,
    GET_HAS_ACHIEVEMENT_BY_ID, GET_MAP_PATCH_STATE, GET_MAP_PIN_STATE, GET_MAX_LEVEL, GET_ONLINE_STATISTIC,
    GET_PARTY_PICKER_GUI_STATUS, GET_PLATFORM, GET_PLAY_TIME, GET_PLAYER_MAP_PATCH, GET_PLAYER_MAP_PIN,
    GET_PRC_ENABLED, GET_QUICKSLOT, GET_SHOW_SPECIAL_MOVE_FLOATIES, GET_STRING_BY_STRING_ID, GET_TIME,
    HIGHLIGHT_GUI_ELEMENT, INCREMENT_ACHIEVEMENT_COUNT_BY_ID, IS_PRC, IS_PRC_AVAILABLE, LINK_AREA_MINI_MAPS,
    LOAD_CUTSCENE, LOCK_QUICKSLOT_BAR, LOG_STORY_EVENT, OPEN_FADE_MAP, OPEN_INVENTORY, OPEN_ITEM_UPGRADE_GUI,
    OPEN_JOURNAL_PRC_TAB, OPEN_PRIMARY_WORLD_MAP, OPEN_STORE, PLAY_CUTSCENE, PLAY_MOVIE, PLAY_MUSIC, PLAY_SOUND,
    PLAY_SOUND_OBJECT, PLAY_SOUND_SET, PRELOAD_CHAR_GEN, READ_INI_ENTRY, REMOVE_QUEST, RESET_ATMOSPHERE,
    REVEAL_CURRENT_MAP, SAVE_GAME_POST_CAMPAIGN, SCREENSHOT, SEND_ONLINE_SCREEN_SHOT, SEND_ONLINE_TELEMETRY,
    SEND_TO_RUN_DATABASE, SET_ATMOSPHERE, SET_ATMOSPHERE_RGB, SET_AUTO_LEVEL_UP, SET_CAN_LEVEL_UP,
    SET_CHAMPIONSHIP_SCOREBOARD_ENTRY, SET_CHEAT_USED_FLAG, SET_DEATH_HINT, SET_GAME_COMPLETION_PERCENTAGE,
    SET_GAME_MODE, SET_LOAD_HINT, SET_LOAD_IMAGE, SET_LOC_NAME, SET_LOOK_AT_ENABLED, SET_MAP_PATCH_STATE,
    SET_MAP_PIN_STATE, SET_MUSIC_INTENSITY, SET_MUSIC_VOLUME_STATE_BY_TAG, SET_PARTY_PICKER_GUI_STATUS,
    SET_PARTY_PICKER_STAGE, SET_PHYSICS_CONTROLLER, SET_QUICKSLOT, SET_QUICKSLOT_BAR, SET_SOUND_SET, SET_STORY_PLOT,
    SET_TOURNAMENT_SCOREBOARD_ENTRY, SET_TRAINING_MODE, SET_WORLD_MAP_GUI_STATUS, SET_WORLD_MAP_LOCATION_LOC_NAME,
    SET_WORLD_MAP_LOCATION_STATUS, SET_WORLD_MAP_PLAYER_LOCATION, SET_WORLD_MAP_PRIMARY, SET_WORLD_MAP_SECONDARY,
    SET_ZOOM_LEVEL, SHOW_ALL_CODEX_ENTRIES, SHOW_AREA_UNLOCKED_NOTIFICATION, SHOW_CHAMPIONSHIP_SCOREBOARD_GUI,
    SHOW_CHANTERS_GUI, SHOW_CRAFTING_GUI, SHOW_DEATH_SCREEN, SHOW_FLOATY_ICON, SHOW_GENERAL_SCOREBOARD_GUI,
    SHOW_PARTY_PICKER_GUI, SHOW_POPUP, SHOW_SPEC_UNLOCKED_NOTIFICATION, SHOW_START_MENU,
    SHOW_TOURNAMENT_SCOREBOARD_GUI, SHOW_TUTORIAL, START_CHAR_GEN, STOP_MUSIC, STOP_SOUND, STOP_SOUND_OBJECT,
    TAKE_SCREENSHOT, TOGGLE_GAME_PAUSE, UNLOCK_ACHIEVEMENT, UNLOCK_ACHIEVEMENT_BY_ID, UPDATE_ONLINE_STATISTIC,
    WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER, WORLD_MAP_START_TRAVELLING,
};
use crate::scripting::functions::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// The achievements table (`achievements.gda`, table 268, 0x10C): `InitializeOfflineAchievements` 0x00486B80 finds it by the
/// `PUSH 0x10c` at 0x00486BC5.
pub(crate) const ACHIEVEMENTS: i32 = 268;
/// The classes table (`classes.gda`, table 3).
const CLASSES: i32 = 3;

/// The most achievements the initialiser takes from the table, the exe's own limit and no cell of the table (`CMP EDI,
/// 0x190` at 0x00486BE8; a longer table's count is set to it at 0x00486C8C).
pub(super) const MAX_ACHIEVEMENTS: i32 = 400;
/// The target of a record whose row's `UnlockedAt` is below 0 (the dword stored at 0x0048749B).
pub(super) const NO_ACHIEVEMENT_TARGET: i32 = -1;
/// The `UnlockedAt` the rows start from, kept where the table has no such cell (the local set at 0x00486E40, which the
/// getter called at 0x00486F92 writes over).
pub(super) const FIRST_ACHIEVEMENT_TARGET: i32 = 1;

/// `OnlineFeatures::InitializeOfflineAchievements` (0x00486B80): the `ID`s of the rows of achievements.gda the online
/// layer makes its records of, in the table's order; none with no table (`GdaStore::FindTable`'s null, 0x00486BD7). Only
/// the first 400 rows are read (0x00486BE8 to 0x00486C8C): the rest give no record and do not count for the largest id.
/// A row's record is placed at its id, with its `AchievementID` as its name (0x00487041) and its `UnlockedAt` as its
/// target ([`achievement_target`]). Paragon keeps no array of records: its commands read the row when they need it, which
/// is also what a second run does for a record already made (0x00487385: the unlocked byte and the count are kept).
///
/// Left as it was, each for code the facts store does not hold:
/// - a row for whose `GroupID` (0x781B98A7) the getter answers false gets no record (`JZ` at 0x00486EB3), and one whose
///   `UnlockedAt` the getter leaves unwritten takes the row before's (the local is set once, 0x00486E40, and never
///   again): both rest on what the table's getters by row id answer for a cell (`M2DA::GetStringByRowId` 0x004EBD80,
///   `M2DA::GetIntByRowId` 0x004EBE20);
/// - a row with an id of 400 or more (0x004870A1) or a name of 32 characters or more (0x004870AF) keeps its name and the
///   target its record was constructed with, as does an id no row has: that target is the constructor's
///   (`OnlineFeatures::Achievement::Achievement` 0x00474290, through the resize 0x00485770), taken here as 1;
/// - the record's texts, icon, points and flags and the sorted list (+0x6F00, `std::_Sort` 0x00481B50) are the
///   achievements screen's, which Paragon does not have.
fn initialize_offline_achievements(data: &dyn crate::world::game::Data) -> Option<Vec<i32>> {
    let rows = data.m2da_rows(ACHIEVEMENTS, "")?.min(MAX_ACHIEVEMENTS);
    Some(
        (0..rows)
            .filter_map(|i| data.m2da_row_id(ACHIEVEMENTS, i, ""))
            .collect(),
    )
}

/// An achievement's name, the table's `AchievementID` of its row; none for a row without one (no record, 0x0047DAC0), or
/// for a row past the 400 the initialiser reads (0x00486B80).
fn achievement_name(data: &dyn crate::world::game::Data, id: i32) -> Option<String> {
    let unread = data
        .m2da_rows(ACHIEVEMENTS, "")
        .is_some_and(|rows| rows > MAX_ACHIEVEMENTS)
        && initialize_offline_achievements(data).is_some_and(|ids| !ids.contains(&id));
    if unread {
        return None;
    }
    data.m2da_string(ACHIEVEMENTS, "AchievementID", id, "")
        .filter(|n| !n.is_empty())
}

/// `OnlineFeatures::UnlockAchievementByIndex` (0x0047DAC0): the record of the id is unlocked (+0x10C, with its name) when
/// it has one (an id below the records' count, 0x0047DB29) whose name is not empty (+0x14, the name's length, 0x0047DB4F);
/// any other id, or a record already unlocked (0x0047DB37), is left as it is. The sending to the online service and its
/// telemetry (`SendOnlineRecords` 0x00474770, `ForScript_SendOnlineTelemetry` 0x0047D4D0) and the answer, which both callers
/// drop, are not kept. With no tables the id alone is kept.
fn unlock_achievement_by_index(ui: &mut super::Interface, data: Option<&dyn crate::world::game::Data>, id: i32) {
    match data {
        None => {
            ui.achievements.insert(id);
        }
        Some(d) => {
            if let Some(name) = achievement_name(d, id) {
                ui.unlock_achievement(id, name);
            }
        }
    }
}

/// The target of an achievement's record, the count that unlocks it: the row's `UnlockedAt` (column 0xE43D219B, read at
/// 0x00486F92), -1 where that is below 0 (`JL` at 0x00487092, stored at 0x0048749B), 1 where the cell is empty.
fn achievement_target(data: &dyn crate::world::game::Data, id: i32) -> i32 {
    match data.m2da_int(ACHIEVEMENTS, "UnlockedAt", id, "") {
        Some(target) if target < 0 => NO_ACHIEVEMENT_TARGET,
        Some(target) => target,
        None => FIRST_ACHIEVEMENT_TARGET,
    }
}

/// The record whose name is the string, as `OnlineFeatures::UnlockAchievementByName` (0x0047D7C0) finds it: the records
/// walked from index 0 up (the loop at 0x0047D810), each the table's row of that `ID` (the initialiser 0x00486B80 places a
/// row's record at its id), its `AchievementID` compared exactly (`std::operator==` 0x004C0DE0); so of equal names the
/// smallest id, whatever the rows' order. An empty name finds none (0x0047D7F9).
pub(super) fn achievement_id(data: &dyn crate::world::game::Data, name: &str) -> Option<i32> {
    initialize_offline_achievements(data)?
        .into_iter()
        .filter(|&id| id >= 0 && achievement_name(data, id).is_some_and(|n| n == name))
        .min()
}

/// The largest `ID` of the achievements table: the online layer's offline loader sizes its array of records to it plus one,
/// so every id from 0 to it has a record. Of the rows the initialiser reads, and never below 0 (the running largest starts
/// at 0, `XOR EBX, EBX` at 0x00486CA8, and only a larger id replaces it, 0x00486CD5).
fn largest_achievement_id(data: &dyn crate::world::game::Data) -> Option<i32> {
    Some(initialize_offline_achievements(data)?.into_iter().fold(0, i32::max))
}

/// The hash of the column name `StrRef`, the immediate SETDEATHHINT gives the table's int getter (0x00660E7A).
pub const STRREF_HASH: u32 = 0x4063_41BE;

/// `ScriptCommand::SETDEATHHINT` (0x00660DC0): the StrRef of row `hint` in hint table `table` (205 `deathhints` by
/// default). The table's int getter by row ID and column hash (slot +0x28, `CALL EDX` at 0x00660E82) reads it. The
/// value is handed to `LocString::LocString` (0x004D1C70) as it was read, 0 and negative ones too, and becomes the death
/// screen's hint text (slot +0x54 on the GUI's +0xC0, 0x00660EAE). None, and the earlier hint stays, when the install has
/// no such table (`JZ` at 0x00660E6A) or the getter finds no such row or cell (`JZ` at 0x00660E86).
///
/// Left: the death GUI's lookup (scene 0x13 by the GUI manager's slot +0x60, `JZ` at 0x00660E54), a scene the client
/// always holds; the hint is `Interface::death_hint` here, the StrRef itself, as the LocString keeps the id
/// (`SetStringId` 0x004D1C50) for the screen to read its text. The temporary's destructor (0x004C0DB0, 0x00660EBC)
/// frees memory alone.
pub fn set_death_hint(data: &dyn crate::world::game::Data, table: i32, hint: i32) -> Option<u32> {
    data.m2da_int_hashed(table, STRREF_HASH as i32, hint)
        .map(|strref| strref as u32)
}

/// `ScriptCommand::SETLOADHINT` (0x00660EE0): the StrRef of row `hint` in hint table `table` (206 `loadhints` by
/// default), read as SETDEATHHINT reads its own: the table's int getter by row ID and the column hash 0x406341BE (slot
/// +0x28, `CALL EDX` at 0x00660FA2), the value handed to `LocString::LocString` (0x004D1C70) as it was read, 0 and negative
/// ones too, and on to the Loading scene's text (`ForScript_SetLoadHint` 0x00652730). None, and the earlier hint stays,
/// when the install has no such table (`JZ` at 0x00660F8A) or the getter finds no such row or cell (`JZ` at 0x00660FA6).
///
/// Left: the Loading scene's lookup (scene 0x0E by the GUI manager's slot +0x60, `JZ` at 0x00660F74), a scene the client
/// always holds; the hint is `Interface::load_hint` here, the StrRef itself, as the LocString keeps the id for the
/// loading screen to read its text. The temporary's destructor (0x004C0DB0, 0x00660FD2) frees memory alone.
pub fn set_load_hint(data: &dyn crate::world::game::Data, table: i32, hint: i32) -> Option<u32> {
    data.m2da_int_hashed(table, STRREF_HASH as i32, hint)
        .map(|strref| strref as u32)
}

const NOTHING_YET: &[(u16, u8)] = &[
    // TakeScreenshot 0x00653700: needs both strrefs in a talk table and the AutoScreenshots option, then hands a message to the game mode controller; the host writes the file (no game state).
    (TAKE_SCREENSHOT, 5),      // TakeScreenshot: the achievement screenshots
    (SCREENSHOT, 3),           // Screenshot (0x0064E7B0): pops its arguments, takes none
    (SEND_TO_RUN_DATABASE, 1), // SendToRunDatabase: the game's telemetry
    (SET_LOAD_HINT, 2),        // SetLoadHint: kept in `load_hint` (the arguments are popped there, before this list)
    (SET_ATMOSPHERE_RGB, 4),   // SetAtmosphereRGB: its parameter checked (interface_function)
    // PreloadCharGen 0x00651770: calls the backend preload (0x007C0480) and pops nothing; a resource warm-up, no state.
    (PRELOAD_CHAR_GEN, 0),            // PreloadCharGen: no character generation yet
    (CHAR_GEN_CLEAR_ABILITY_LIST, 2), // CharGen_ClearAbilityList: done in interface_function
    (SET_LOAD_IMAGE, 1),              // SetLoadImage: no loading screen
    // ShowAllCodexEntries 0x006658B0 (ForScript_ShowAllCodexEntries 0x00760250: every plot of a codex type, each of its flags set TRUE by SetPlotFlag with no script): a debug command; a census of every .ncs of the install finds no script that calls command 619, so it
    // stays a no-op (the ledger's not-needed rows, 0x006658B0 and 0x00760250).
    (SHOW_ALL_CODEX_ENTRIES, 0), // ShowAllCodexEntries: no codex yet
    // SendOnlineTelemetry 0x00652170 (ForScript_SendOnlineTelemetry 0x0047D4D0: gated on the online layer being on and signed in, then a call to the service): nothing in a GOG install.
    (SEND_ONLINE_TELEMETRY, 3), // SendOnlineTelemetry: no online services
    // UploadScreenshot 0x0066C580: uploads only when signed in to the online service; nothing in a GOG install.
    (SEND_ONLINE_SCREEN_SHOT, 3), // SendOnlineScreenShot
    // UpdateStat 0x00651EC0 (ForScript_UpdateOnlineStatistic 0x0047F5F0: only with the online layer's byte +0xDE (0x0047F62C), it truncates the name to 64 and the text to 255 characters and hands the record to the service): nothing in a GOG install.
    (UPDATE_ONLINE_STATISTIC, 5), // UpdateOnlineStatistic
    // OpenJournalPRCTab 0x00666CB0: opens the DLC store tab of the journal GUI; no store (no shipped script calls it).
    (OPEN_JOURNAL_PRC_TAB, 1), // OpenJournalPRCTab: no DLC store
    // DEBUG_SpawnDebugger 0x00654D10: sets the VM debugger request only when the module is a toolset run.
    (DEBUG_SPAWN_SCRIPT_DEBUGGER, 0), // DebugSpawnScriptDebugger: no script debugger
    // DEBUG_SendRawInputEvent 0x00651AD0: a no-op in the exe after its two pops.
    (DEBUG_SEND_RAW_INPUT_EVENT, 2), // DEBUG_SendRawInputEvent: no input is faked
    // DEBUG_SetCursorPosition 0x00651B90: a no-op in the exe after its two pops.
    (DEBUG_SET_CURSOR_POSITION, 2), // DEBUG_SetCursorPosition
];

/// GUIs a script opens, by number, argument count and name: their arguments taken and the GUI
/// named in the log (the screens are the host's, which shows them and tells `gui_opened`; ShowChantersGUI also builds
/// the board, chanters.rs).
const GUIS: &[(u16, u8, &str)] = &[
    (OPEN_INVENTORY, 3, "inventory"),           // OpenInventory
    (SHOW_CHANTERS_GUI, 1, "chanter's board"),  // ShowChantersGUI
    (SHOW_CRAFTING_GUI, 1, "crafting"),         // ShowCraftingGUI
    (OPEN_ITEM_UPGRADE_GUI, 0, "item upgrade"), // OpenItemUpgradeGUI
    (SHOW_START_MENU, 1, "start menu"),         // ShowStartMenu
    (PLAY_MOVIE, 1, "movie"),                   // PlayMovie
    (BEGIN_SLIDESHOW, 1, "slideshow"),          // BeginSlideshow
    // LoadCutscene 0x0066D230 (the GUI table pops its six arguments; the cutscene itself is cutscene.rs and the host).
    (LOAD_CUTSCENE, 6, "cutscene"), // LoadCutscene
    // PlayCutscene 0x00651240: pops one object and does nothing else.
    (PLAY_CUTSCENE, 1, "cutscene played"), // PlayCutscene
    // ShowGeneralScoreboardGUI 0x00663030 (scene 0x18), 0x006630D0 championship (0x19), 0x00663170 tournament (0x1A): GUI mode 3, paused, GUI_OPENED.
    // ShowGeneralScoreboardGUI 0x00663030 pops nothing (`RET 0x8` with no stack read) and answers 0; all it does is send
    // `SetFullScreenGUIMessage("GeneralScoreboard")` (the name at 0xB07F58, 0x00663053) to the GUI system (0x0066308A).
    // Left: the scene's opening. `GUIGeneralScoreboard`'s constructor (0x0072D440) gives the scene the movie
    // `GeneralScoreboard`, which the install has not (dev/GUI_SCENES.md, row 0x18: no movie, not met in play), so Paragon
    // keeps no such screen and the message names none; the command is taken, logged, and the script goes on.
    (SHOW_GENERAL_SCOREBOARD_GUI, 0, "general scoreboard"), // ShowGeneralScoreboardGUI
    (SHOW_CHAMPIONSHIP_SCOREBOARD_GUI, 0, "championship scoreboard"), // ShowChampionshipScoreboardGUI
    (SHOW_TOURNAMENT_SCOREBOARD_GUI, 0, "tournament scoreboard"), // ShowTournamentScoreboardGUI
];

/// script.ldf's `EVENT_TYPE_TRAINING_BEGIN`.
const TRAINING_BEGIN: i32 = 1059;

/// SetAtmosphereRGB's sun colour (`SUB ECX, 0x14; JZ` at 0x00664DE5: the case at 0x00664E4C).
pub const SUN_COLOUR: i32 = 20;
/// SetAtmosphereRGB's cloud colour (`SUB ECX, 1; JZ` at 0x00664DEA: the case at 0x00664E25).
pub const CLOUD_COLOUR: i32 = 21;
/// SetAtmosphereRGB's fog colour (`SUB ECX, 2; JZ` at 0x00664DEF: the case at 0x00664DFF).
pub const FOG_COLOUR: i32 = 23;
/// The SetAtmosphere ids whose floats the sun colour writes: block +0x28, +0x2C, +0x30 (0x00664E50..0x00664E5E), the
/// offsets SetAtmosphere's cases 0, 1 and 2 write (0x00664A8B, 0x00664AA3, 0x00664ABB).
pub const SUN_COLOUR_FLOATS: [i32; 3] = [0, 1, 2];
/// The SetAtmosphere ids whose floats the cloud colour writes: block +0x68, +0x6C, +0x70 (0x00664E29..0x00664E37), the
/// offsets SetAtmosphere's cases 11, 12 and 13 write (0x00664B7B, 0x00664B93, 0x00664BAB).
pub const CLOUD_COLOUR_FLOATS: [i32; 3] = [11, 12, 13];

impl Functions<'_> {
    /// The objects of a kind and a tag in the controlled creature's area, as the exe walks that
    /// area's object list for ActivateSoundByTag and SetMusicVolumeStateByTag (sounds.md); the
    /// tag compared as the engine compares one: ordinal and case-sensitive over the whole string (`0x004C0DE0` over
    /// std::wstring::compare 0x00414170, whose loop 0x00413800 folds nothing; sounds.md). None with no controlled creature.
    pub(super) fn in_players_area(&self, kind: ObjectType, tag: &str) -> Vec<u32> {
        let Some(area) = self
            .world
            .get(crate::game::party::selection::controlled(self.world))
            .map(|o| o.area)
        else {
            return Vec::new();
        };
        self.world
            .ids()
            .into_iter()
            .filter(|&id| {
                self.world
                    .get(id)
                    .is_some_and(|o| o.kind == kind && o.area == area && o.tag == tag)
            })
            .collect()
    }

    /// SetTrainingMode (`ForScript_SetTrainingMode` 0x00692E90 on the module's tutorial control; DAOLib dev/CAMERA.md and
    /// dev/script_commands/inventory.md, read again here for the details):
    /// - a session is dropped (0) when `ShowTutorials` is off, above 32, or its bit is set in `CompletedTraining`
    ///   (0x00692EBF..0x00692EF8);
    /// - a change from the session under way marks that one completed (its bit, 0x00692F30..0x00692F4F; the options are then
    ///   saved, the host's) and resets the step and expected event (no reader here yet: BeginTrainingStep keeps none);
    /// - a session begun pauses in explore or combat (game mode 0 or 1: `SetPaused(1, 0)`, 0x00692F7B..0x00692F9B), is
    ///   kept, and raises EVENT_TYPE_TRAINING_BEGIN (0x423, 1059) with the session as int 0, delivered at once to the
    ///   controlled creature (0x00692FD6..0x0069304D: GetControlledCreature then DeliverEventScript; none, nothing), the
    ///   script engineevents.gda names (genev_tutorial);
    /// - 0 ends the session: kept 0, the GUI highlights cleared (0x0060EAE0, only here), the tutorial's input mode popped (the
    ///   host's), then by the game mode: explore or combat unpaused (`SetPaused(0, 0)`, 0x00693140); the full-screen GUI mode
    ///   (3) forgets the pause it kept as it was entered (+0x94 cleared, 0x006930E6), and so does character creation (0xB,
    ///   +0x85, 0x00693109), so their leaves unpause; in the party picker's (0xC) its scene does (`GUIPartyPicker` +0xC0,
    ///   0x0069312F: scene 0x1B of the GUI system, slot +0x60, [`crate::gui::Interface::picker_was_paused`]), so its `Close` puts
    ///   no pause back.
    ///
    /// The pause is the game's (`CClientExoApp::SetPaused` 0x005D6740, [`crate::world::World::set_paused`]): the begin pauses before the
    /// session is kept (0x00692F9B, 0x00692FD0) and the ending unpauses after it is cleared (0x00693064, 0x00693140), so the
    /// training's refusal of an unpause never meets its own ending.
    ///
    /// The input mode `TrainingTutorialMode` that the exe pushes with a session begun (0x00692FBE) and pops when it ends (0x006930A2)
    /// is the host's input groups (`input/contexts.rs`), which reads `Interface::training_mode`.
    pub(crate) fn set_training_mode(&mut self, requested: i32) -> Result<(), String> {
        let ui = &mut self.world.interface;
        let mut mode = requested;
        if mode != 0 {
            let bit = if ui.tutorials.show && mode <= 32 {
                ((mode - 1) & 31) as u32
            } else {
                mode = 0;
                31
            };
            // With the option off the bit tested is 31 (a shift by -1): a set one only drops a session already 0.
            if ui.completed_training & (1u32 << bit) != 0 {
                mode = 0;
            }
        }
        if mode == ui.training_mode {
            return Ok(());
        }
        // A change resets the step and the event waited for (0x00692F18).
        ui.tutorials.waiting = None;
        let old = ui.training_mode;
        if old != 0 {
            // SHL by CL = old - 1 (0x00692F3E): the CPU masks the count to five bits.
            ui.completed_training |= 1u32 << ((old - 1) & 31);
        }
        if mode == 0 {
            // The ending clears every GUI highlight (0x0069307B, 0x0060EAE0), then works by the game mode (0x006930BE).
            ui.training_mode = 0; // 0x00693064
            ui.gui_highlights = [None; GUI_HIGHLIGHTS];
            let game_mode = ui.game_mode; // GetGameMode, CALL 0x005D5E70 at 0x006930BE
            match game_mode {
                GameMode::Explore | GameMode::Combat => {
                    self.world.set_paused(false); // `SetPaused(0, 0)`, 0x00693140
                }
                GameMode::Gui => ui.gui_was_paused = false, // GameModeGUI +0x94, 0x006930E6
                GameMode::CharGen => ui.chargen.was_paused = false, // GameModeCharGen +0x85, 0x00693109
                GameMode::PartyPicker => ui.picker_was_paused = false, // GUIPartyPicker +0xC0, 0x0069312F
                _ => {}
            }
            return Ok(());
        }
        if ui.game_mode.is_explore_or_combat() {
            self.world.set_paused(true); // `SetPaused(1, 0)`, 0x00692F9B
        }
        self.world.interface.training_mode = mode; // 0x00692FD0
        let controlled = crate::game::party::selection::controlled(self.world);
        if self.world.get(controlled).is_some() {
            let mut event = crate::scripting::events::EventData::new(TRAINING_BEGIN);
            event.ints = vec![mode];
            // Delivered to genev_tutorial, as `SendEvent` does (0x0069304D).
            if let Err(error) = self.deliver(controlled, event, crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT) {
                self.log.push(format!("training begin {mode}: {error}"));
            }
        }
        Ok(())
    }

    /// A sky parameter set on the controlled creature's area (SetAtmosphere, SetAtmosphereRGB): one entry per float of the
    /// block (a colour that shares SetAtmosphere's floats is set as those ids, [`SUN_COLOUR_FLOATS`]), kept for the host to apply
    /// over the area's sky; the last value of a parameter wins. The area is `ScriptBackend::GetControlledArea` (0x0062FD10, called
    /// by the handlers at 0x00664A52, 0x00664DCA and 0x00664E8D): the controlled creature's, 0 with an empty party list, no
    /// such creature or a creature in no area, and the handlers then do nothing.
    fn set_atmosphere(&mut self, param: i32, value: [f32; 3]) {
        let area = crate::game::party::selection::get_controlled_area(self.world); // GetControlledArea's call, 0x00664A52
        if area.is_none() {
            return;
        }
        let sky = &mut self.world.interface.atmosphere;
        match sky.iter_mut().find(|(p, _)| *p == param) {
            Some(entry) => entry.1 = value,
            None => sky.push((param, value)),
        }
    }

    pub(crate) fn interface_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        if command == SET_ATMOSPHERE_RGB {
            // SetAtmosphereRGB (0x00664D60, DAOLib dev/script_commands/Party.md): the sun's (20),
            // the clouds' (21) and the fog's (23) colour on the controlled creature's area; any other
            // parameter fails the script (the handler returns -640). A cell that is no int, then three
            // that are no floats, fail it with -639 (0x00664D76).
            let param = m.pop_int()?;
            let mut rgb = [0.0; 3];
            for c in &mut rgb {
                *c = m.pop_float()?;
            }
            // The area test comes first (GetControlledArea's call at 0x00664DCA, JZ at 0x00664DD1): with none, any parameter returns 0.
            let area = crate::game::party::selection::get_controlled_area(self.world); // GetControlledArea's call, 0x00664DCA
            if area.is_none() {
                return Ok(());
            }
            // The sun's and the clouds' colours are the three floats of the block that SetAtmosphere's ids write (the same
            // offsets): each channel is set as that id, so either command's later write is the one the sky keeps. The fog's
            // (+0x00..+0x08, 0x00664E03..0x00664E10) is written by no SetAtmosphere id and stays one entry.
            let channels = match param {
                SUN_COLOUR => SUN_COLOUR_FLOATS,
                CLOUD_COLOUR => CLOUD_COLOUR_FLOATS,
                FOG_COLOUR => {
                    self.set_atmosphere(param, rgb);
                    return Ok(());
                }
                _ => return Err(format!("SetAtmosphereRGB: parameter {param} is not a colour (-640)")), // 0x00664DF4
            };
            for (id, value) in channels.into_iter().zip(rgb) {
                self.set_atmosphere(id, [value, 0.0, 0.0]);
            }
            return Ok(());
        }
        if command == ADD_GENERAL_SCOREBOARD_ENTRY {
            // AddGeneralScoreboardEntry (0x00663210, ForScript_AddGeneralScoreboardEntry 0x0072D860): an entry appended to the scoreboard scene's list, no cap.
            // The name, then five ints (victories, defeats, fatalities, qualified, dead); a cell of another kind fails the
            // command (-639, the jumps to 0x00663262). The two flags are any non-zero (`SETNZ` at 0x00663319, 0x00663320).
            // Left: the two null tests before the append. The GUI system (`ClientExoApp`+0x158, 0x00663304) is there
            // while a script runs, and its slot 0x60 (`GUISystem::Scene` 0x00523FD0, a lookup in the scene map at +0x58,
            // called with 0x18 at 0x0066330F) always finds the scene: the system's constructor makes
            // `GUIGeneralScoreboard` and adds it under 0x18 (`AddScene` 0x005240D0 at 0x006153A8) whatever the install
            // has, shown or not, so an entry added before ShowGeneralScoreboardGUI is kept.
            let name = m.pop_string()?.to_string();
            let (victories, defeats, fatalities) = (m.pop_int()?, m.pop_int()?, m.pop_int()?);
            let (qualified, dead) = (m.pop_int()? != 0, m.pop_int()? != 0);
            let entry = ScoreboardEntry {
                name,
                victories,
                defeats,
                fatalities,
                qualified,
                dead,
            };
            self.world.interface.general_scoreboard.push(entry);
            return Ok(());
        }
        if matches!(
            command,
            SET_CHAMPIONSHIP_SCOREBOARD_ENTRY | SET_TOURNAMENT_SCOREBOARD_ENTRY
        ) {
            // SetChampionshipScoreboardEntry (0x00663380, ForScript_SetChampionshipScoreboardEntry 0x0072C210, ids 0 to 30) and SetTournamentScoreboardEntry (0x006634B0, ForScript_SetTournamentScoreboardEntry 0x0072B690, ids 0 to
            // 14): the fixed slot's name, winner (or defeated) and is-player flags; an id out of range (compared unsigned) is
            // dropped.
            // SetChampionshipScoreboardEntry pops the id, the name, the winner flag and the is-player flag (0x006633C1,
            // 0x006633E6, 0x00663419, 0x00663435); a cell of another kind fails the command (-639, 0x006633FC). The flags
            // are any non-zero (`SETNZ` at 0x00663460, 0x00663468). Left: its two null tests before the write. The GUI
            // system (`ClientExoApp`+0x158, 0x0066344A) is there while a script runs, and its slot 0x60
            // (`GUISystem::Scene` 0x00523FD0, a lookup in the scene map at +0x58, called with 0x19 at 0x00663455) always
            // finds the scene: the system's constructor makes `GUIChampionshipScoreboard` (0x0072C890) and adds it under
            // 0x19 (`AddScene` 0x005240D0 at 0x006153E1) whatever the install has, shown or not, so an entry set before
            // ShowChampionshipScoreboardGUI is kept.
            let id = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
            let name = m.pop_string()?.to_string();
            let (flag, is_player) = (m.pop_int()? != 0, m.pop_int()? != 0);
            let ui = &mut self.world.interface;
            let slots = if command == SET_CHAMPIONSHIP_SCOREBOARD_ENTRY {
                &mut ui.championship_scoreboard
            } else {
                &mut ui.tournament_scoreboard
            };
            if let Some(slot) = slots.get_mut(id) {
                *slot = BracketEntry { name, flag, is_player };
            }
            return Ok(());
        }
        // RevealCurrentMap 0x00665030 (the interface records the area; the host fills the bitmap).
        if command == REVEAL_CURRENT_MAP {
            // RevealCurrentMap (0x00665030): the explored-map bitmap of the controlled creature's area filled with 0xFF; nothing
            // without a controlled creature (the host owns the bitmap and the minimap refresh 0x007C9D70).
            // `GetControlledCreatureArea` CALL 0x00665036, JZ at 0x0066503D: no area of the controlled creature, nothing.
            if let Some(area) = crate::game::party::selection::get_controlled_creature_area(self.world)
                && !self.world.interface.revealed_maps.contains(&area)
            {
                self.world.interface.revealed_maps.push(area);
            }
            return Ok(());
        }
        if command == LOG_STORY_EVENT {
            // LogStoryEvent (0x00666DA0): an id above 0 (`JLE` at 0x00666DF6) is logged with an empty string (0x00666E13).
            let id = m.pop_int()?;
            if id > 0 {
                self.world.for_script_log_story_event(id, ""); // CALL 0x00643BF0 at 0x00666E36
            }
            return Ok(());
        }
        if command == FB_SET_EFFECT_RESOURCE {
            // FB_SetEffectResource (0x00651880): the effect, its float resource and the value, for the renderer, which ignores
            // an unknown effect or a resource that is not a float.
            let effect = m.pop_string()?.to_string();
            let resource = m.pop_string()?.to_string();
            let value = m.pop_float()?;
            self.world.interface.fb_effect_resources.push((effect, resource, value));
            return Ok(());
        }
        if command == FB_SET_EFFECT_ENABLED {
            // FB_SetEffectEnabled (0x006519B0): the effect switched on (any non-zero) or off.
            let effect = m.pop_string()?.to_string();
            let on = m.pop_int()? != 0;
            self.world.interface.fb_effect_enabled.push((effect, on));
            return Ok(());
        }
        if command == BEGIN_TRAINING_STEP {
            // BeginTrainingStep (0x00663760 over 0x00693190): the step, the event the tutorial waits for and its argument
            // (0 for any), kept where TutorialControl::send_event reads them (0x00693290: an event of the type, and the argument
            // 0 or equal), then every GUI highlight cleared (0x0060EAE0). A cell that is no int fails the command (-639, the
            // jumps to 0x00663777); the argument is popped only for more than 2 arguments (`Functions::call` puts a 0 under a
            // shorter call). The step is stored only with a module (`GetModule` 0x005D4FC0 null, the jump at 0x006637C8:
            // nothing); the control's own null test (0x006637DC) is left: the control is a value of the world's interface.
            let step = m.pop_int()?; // StackPopInteger, CALL 0x00A2F3C0 at 0x0066376E
            let kind = m.pop_int()?; // StackPopInteger at 0x0066378D
            let arg = m.pop_int()?; // StackPopInteger at 0x006637AE
            if self.world.get(self.world.module()).is_none() {
                return Ok(());
            }
            let ui = &mut self.world.interface; // ForScript_BeginTrainingStep, CALL 0x00693190 at 0x006637FD
            ui.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
                step,
                kind,
                event: (arg != 0).then_some(arg as u64),
            });
            ui.gui_highlights = [None; GUI_HIGHLIGHTS];
            return Ok(());
        }
        if command == HIGHLIGHT_GUI_ELEMENT {
            // HighlightGuiElement (0x00663D30 over 0x0060EA60): the element's on flag and argument, for an element below the
            // array's count (unsigned); never turned off by this command.
            let element = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
            let arg = m.pop_int()?;
            if let Some(slot) = self.world.interface.gui_highlights.get_mut(element) {
                *slot = Some(arg);
            }
            return Ok(());
        }
        if command == SET_ATMOSPHERE {
            // SetAtmosphere (0x00664A10): one float into the live sky block by parameter id (30 cases; the colour ids 8, 19, 20,
            // 21 and 23, and any above 29, return -640 and fail the script). Id 29 writes block +0x7C. Nothing without a
            // controlled area.
            let param = m.pop_int()?;
            let value = m.pop_float()?;
            // The area test comes first (GetControlledArea's call at 0x00664A52, JZ at 0x00664A59): with none, any parameter returns 0.
            let area = crate::game::party::selection::get_controlled_area(self.world); // GetControlledArea's call, 0x00664A52
            if area.is_none() {
                return Ok(());
            }
            if !(0..=29).contains(&param) || matches!(param, 8 | 19 | 20 | 21 | 23) {
                return Err(format!(
                    "SetAtmosphere: parameter {param} has no float in the sky block (-640)"
                ));
            }
            self.set_atmosphere(param, [value, 0.0, 0.0]);
            return Ok(());
        }
        if command == RESET_ATMOSPHERE {
            // ResetAtmosphere (0x00664E80): the live sky restored from the area's own block, undoing every set.
            // Nothing without a controlled area (GetControlledArea's call at 0x00664E8D, JZ at 0x00664E94).
            let area = crate::game::party::selection::get_controlled_area(self.world); // GetControlledArea's call, 0x00664E8D
            if area.is_some() {
                self.world.interface.atmosphere.clear();
            }
            return Ok(());
        }
        // SetAutoLevelUp 0x0066B900.
        if command == SET_AUTO_LEVEL_UP {
            // SetAutoLevelUp (0x00719B10, DAOLib dev/script_commands/inventory.md): the int as
            // given on the creature's party data (tested at +0x1B4, whose quick bars are here: the hero has it, a creature
            // that left the pool keeps it), which a member of the party pool gets at its join: the pool join
            // 0x0063A020 calls SetAutoLevelUp at 0x0063A0C1, before EnsureCreatureAbilities at 0x0063A11C makes the data, so on a
            // first join it does nothing (inventory.md); nothing for a creature without the data.
            // The handler (0x0066B900): the object, then the int (a cell of another kind fails the command, -639: the jumps
            // to 0x0066B91E), then the creature by `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066B956), so an id the party
            // data's map still holds after its creature was destroyed changes nothing.
            let o = m.pop_object()?; // StackPopObject, CALL 0x00A2F6D0 at 0x0066B915
            let auto = m.pop_int()?; // StackPopInteger, CALL 0x00A2F3C0 at 0x0066B93C
            let creature = self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature); // CALL 0x005D58C0 at 0x0066B94F
            if creature && self.world.interface.quickbars.contains_key(&o) {
                // ForScript_SetAutoLevelUp, CALL 0x00719B10 at 0x0066B96E; its party-data test at 0x00719B17
                self.world.interface.auto_level_up.insert(o, auto);
            }
            return Ok(());
        }
        if command == GET_MAX_LEVEL {
            // GetMaxLevel (0x00662F00, inventory.md): the last row index of the experience table
            // (164) whose XP is at most properties.gda's (98) Max for experience (row 19), as the
            // party's constructor works it out; the interface's 25 with no tables at hand.
            // As `CCParty::CCParty` (0x0063B76E-0x0063B801) stores it at +0xC4: 0 unless both tables are found and the
            // Max cell read (0x0063B78D-0x0063B7AD); then the rows from index 0, each passed while its XP cell is read
            // (0x0063B7DD) and at most the cap truncated (`_ftol2_sse`, `JG` at 0x0063B7F2), the last passed kept.
            let level = self.data.map(|d| {
                let (Some(cap), Some(rows)) = (d.m2da_float(98, "Max", 19, ""), d.m2da_rows(164, "")) else {
                    return 0;
                };
                let cap = cap as i32;
                let mut level = 0;
                for i in 0..rows {
                    match d.m2da_row_id(164, i, "").and_then(|id| d.m2da_int(164, "XP", id, "")) {
                        Some(xp) if xp <= cap => level = i,
                        _ => break,
                    }
                }
                level
            });
            m.push(Value::Int(level.unwrap_or(self.world.interface.max_level)));
            return Ok(());
        }
        // SetGameCompletionPercentage 0x00663CD0.
        if command == SET_GAME_COMPLETION_PERCENTAGE {
            // SetGameCompletionPercentage (the call at 0x00663D18 into ForScript_SetGameCompletionPercentage 0x0073BF80,
            // inventory.md): clamped to 0..100. Anything not above 0 (`TEST AH,0x41` at 0x0073BF8A, true for a NaN's
            // unordered compare and for -0.0) becomes the FLDZ's +0.0 (0x0073BF80), so no -0.0 is kept; 100 or more is
            // the float 100.0 (0x00AE752C, `JP` at 0x0073BFAC).
            let p = m.pop_float()?;
            self.world.interface.completion = if p > 0.0 { p.min(100.0) } else { 0.0 };
            return Ok(());
        }
        // CharGen_ClearAbilityList 0x0066A0D0.
        if command == CHAR_GEN_CLEAR_ABILITY_LIST {
            // CharGen_ClearAbilityList (0x0071F160, DAOLib dev/script_commands/spells_combat.md): a creature's abilities
            // of a type removed, by abi_base's AbilityType: 0 for the vectors of talents, spells and skills (1 to 3, the
            // vector of 4 skipped: 0x0071F18B), 1 to 3 that one alone; any other kind nothing (0x0071F17C: the loop
            // starts and ends at 0). Each vector is emptied from its front by `RemoveAbility(ability, type, 0, 1)` (0x0071EF00,
            // the call at 0x0071F1D0), the abilities in the order given ([`crate::game::combat::abilities`]); the creature must
            // be a creature (0x0066A126), the vectors emptied by `ForScript_CharGen_ClearAbilityList` (the call at 0x0066A141). With no tables at hand an ability's vector is not known and it is kept.
            let o = m.pop_object()?;
            let kind = m.pop_int()?;
            let vectors: &[i32] = match kind {
                0 => &[1, 2, 3],
                1 => &[1],
                2 => &[2],
                3 => &[3],
                _ => &[],
            };
            let data = self.data;
            let kind_of = |a: i32| data.and_then(|d| d.m2da_int(1, "AbilityType", a, ""));
            let vector_of = |a: i32| crate::game::combat::abilities::list_of(kind_of(a)); // `GetAbilityVector`, CALL 0x0071F190
            if self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) {
                for &vector in vectors {
                    let held: Vec<i32> = self
                        .world
                        .get(o)
                        .map(|c| {
                            c.abilities
                                .iter()
                                .copied()
                                .filter(|&a| vector_of(a) == Some(vector))
                                .collect()
                        })
                        .unwrap_or_default();
                    for ability in held {
                        crate::world::creature::remove_ability(self, o, ability); // CALL 0x0071EF00 at 0x0071F1D0
                    }
                }
            }
            return Ok(());
        }
        // EnableWeaponTrail 0x0065E420 (the creature's +0xB6D byte).
        if command == ENABLE_WEAPON_TRAIL {
            // EnableWeaponTrail (0x006A01B0): the flag (+0xB6D) is kept, and the weapons told, only where the creature has an
            // animation base (the virtual 0x60 of its +0x70, tested at 0x006A01C0): one made once at its load for a first
            // appearance row whose model kind is not 0 (`AnimBase::Create` 0x00A61770, as `SetAppearanceType` reads it:
            // `Data::model_takes_appearance` answers none for a row with no kind). The host switches its weapons' trails by it.
            let o = m.pop_object()?;
            let on = m.pop_int()?;
            let data = self.data;
            if let Some(c) = self.world.get_mut(o).filter(|c| c.kind == ObjectType::Creature) {
                let first = c.creature.first_appearance.unwrap_or(c.appearance);
                let has_base = data.is_none_or(|d| d.model_takes_appearance(first, first).is_some()); // the virtual 0x60 call at 0x006A01BC
                if has_base {
                    c.creature.weapon_trail = on != 0;
                }
            }
            return Ok(());
        }
        if matches!(
            command,
            SET_QUICKSLOT | GET_QUICKSLOT | SET_QUICKSLOT_BAR | LOCK_QUICKSLOT_BAR
        ) {
            return self.quickslot_command(m, command);
        }
        if command == SET_PHYSICS_CONTROLLER {
            // SetPhysicsController (0x0066BE50, case at 0x0066C01D; DAOLib dev/script_commands/effect_access.md, the key
            // read in dev/COMBAT.md "PHYSICS_DISABLED"): on a creature alone, its local PHYSICS_DISABLED (the engine's
            // well-known variable {0, 0xB}) set to !bEnable through ForScript_SetLocalInt (0x0066C046), then the
            // capsule controller (+0x770) built or destroyed, and the controller's interaction count set to 1 or 0.
            // The write's create flag is 0 (effect_access.md "The create flag": the finder 0x00703BF0 adds a record
            // only on a miss with create set, 0x00703C08), so 839 never creates PHYSICS_DISABLED: it writes it only
            // where the creature already has it (the template loader 0x00704240 and the engine's 0x007BC4DB and
            // 0x007F457A create it), and builds or removes the controller either way.
            // The controller is computed from the creature's state (`has_controller`), so for a creature that has the
            // variable the destroy (0x0069EDC0 at 0x0066C088) is the variable's write; the build
            // (`CreatePhysicsController(-1, -1)`, CALL 0x006B1ED0 at 0x0066C06D) is asked only of a creature that had none
            // before the write (`CMP [ESI+0x770], 0` at 0x0066C052), its snap where its gates now let it build one.
            // Left: the destroy for a creature with no PHYSICS_DISABLED to write. The exe frees its capsule (+0x770) all
            // the same, until the next build; `has_controller` keeps no capsule of its own to free and goes on answering
            // from the gates, so such a creature is only taken out of the controllers' interaction (the count's 0, below).
            let o = m.pop_object()?;
            let enable = m.pop_int()? != 0;
            if !self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) {
                return Ok(()); // the creature cast, slot 0x10 at 0x0066BEB8
            }
            let had = self.has_controller(o);
            if let Some(c) = self
                .world
                .get_mut(o)
                .filter(|c| c.locals.ints.contains_key(PHYSICS_DISABLED))
            {
                c.locals.set_int(PHYSICS_DISABLED, i32::from(!enable)); // CALL 0x00703DB0 at 0x0066C046
            }
            if enable && !had {
                self.world.create_physics_controller(self.data, o); // CALL 0x006B1ED0 at 0x0066C06D
            }
            // `SetControllerInteractionCount` (0x0069EBB0) with 1 (0x0066C076) or 0 (0x0066C091).
            crate::ai::movement::set_controller_interaction_count(self.world, o, i32::from(enable));
            return Ok(());
        }
        if command == SET_SOUND_SET {
            // SetSoundSet(oCreature, sSoundSet) (`ScriptCommand::SETSOUNDSET` 0x00664350): the object, then the string;
            // a creature (GetCreatureById) takes it as its set and its default (`ForScript_SetSoundSet`, flag 1).
            let o = m.pop_object()?;
            let name = m.pop_string()?.to_string();
            crate::world::creature::set_sound_set(self.world, o, &name, true);
            return Ok(());
        }
        if command == SET_LOOK_AT_ENABLED {
            // SetLookAtEnabled(oCreature, bEnabled) (case 0x325 of 0x0066BE50, into `CCCreature::SetLookAtEnabled` 0x0069EA50): the look-at applies it, on its next update (the byte +0x76C).
            // A case of the creature cast alone (slot 0x10 at 0x0066BEB8, `JZ` at 0x0066BEC2): any other object falls
            // through to cases that do not take 0x325, and nothing is asked. The flag is any non-zero (`SETNZ` at 0x0066BFDF).
            let o = m.pop_object()?;
            let enabled = m.pop_int()? != 0;
            if self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) {
                self.world.look_at_asked.push((o, enabled)); // CALL 0x0069EA50 at 0x0066BFE3
            }
            return Ok(());
        }
        if command == SET_LOAD_HINT {
            let hint = m.pop_int()?; // CALL 0x00A2F3C0 at 0x00660F17
            let table = m.pop_int()?; // CALL 0x00A2F3C0 at 0x00660F52 (206 for a shorter call: `Functions::call`)
            // Looked up at the call: a table or row not found returns before ForScript_SetLoadHint (0x00660F8A,
            // 0x00660FA6), the earlier hint kept.
            if let Some(strref) = self.data.and_then(|d| set_load_hint(d, table, hint)) {
                self.world.interface.load_hint = Some(strref);
            }
            return Ok(());
        }
        if matches!(command, CLOSE_QUEST_GROUP | REMOVE_QUEST) {
            // CloseQuestGroup (0x00663F00) and RemoveQuest (0x00663FE0): a name in the journal's plot groups
            // (Journal::IsInPlotGroups 0x006EBAC0: the groups list, and every plot of entry type 14 that the plot manager's
            // load adds to it) is a group: CloseQuestGroup completes its entries (CompletePlotGroup 0x006F5DA0, no event) and
            // RemoveQuest does nothing; any other name is one plot, which CloseQuestGroup completes (CompletePlot 0x006F5380,
            // no event) and RemoveQuest takes out of the journal's lists (RemovePlot 0x006EF5E0).
            // A cell that is no string fails the command (-639, `JNZ` at 0x00663F52 not taken). Nothing more without a journal,
            // the module's (`GetJournal` 0x005D5810 null without a module: `JZ` at 0x00663F7B, and RemoveQuest's after its call).
            let name = m.pop_string()?; // StackPopString, CALL 0x00A2F4C0 at 0x00663F4B
            if self.world.get(self.world.module()).is_none() {
                return Ok(()); // CALL 0x005D5810 at 0x00663F72
            }
            // `Journal::IsInPlotGroups` CALL 0x00663F84 (CloseQuestGroup), 0x00664064 (RemoveQuest).
            let group = self.world.journal.has_group(&name) /* CALL 0x00663F84 */
                || self
                    .plot(&name)
                    .is_some_and(|p| p.entry_type == crate::world::plots::PLOT_GROUP_TYPE);
            match (command, group) {
                (CLOSE_QUEST_GROUP, true) => self.complete_plot_group(&name, false), // CALL 0x006F5DA0 at 0x00663F96
                (CLOSE_QUEST_GROUP, false) => self.complete_plot(&name, false),      // CALL 0x006F5380 at 0x00663FA2
                (_, false) => {
                    self.world.journal.remove_plot(&name);
                }
                _ => {}
            }
            return Ok(());
        }
        if command == SET_ZOOM_LEVEL {
            // SetZoomLevel (0x00666790; DAOLib dev/CAMERA.md): the explore controller's pending zoom (+0x50), clamp(z, 0, 1)
            // x 2 - 1, which the camera's update takes (camera.rs).
            let z = m.pop_float()?;
            // 0x006667CC: `TEST AH,0x41` is also true for an unordered compare, so a NaN takes the <= 0 path and stores -1.
            let z = if z.is_nan() { 0.0 } else { z.clamp(0.0, 1.0) };
            self.world.interface.camera_zoom = Some(z + z - 1.0); // 0x006667E1: value + value - 1.0
            return Ok(());
        }
        if matches!(command, PLAY_MUSIC | STOP_MUSIC) {
            return play_or_stop_music(m);
        }
        if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
            for _ in 0..args {
                m.pop()?;
            }
            return Ok(());
        }
        if command == SET_GAME_MODE {
            // SetGameMode(nGameMode) (0x0065E4E0, then GameModeController::SetGameMode 0x006414A0, the CALL at 0x0065E511, with force 0 and
            // no data). A number script.ldf does not name (outside -1 to 12) indexes the controller's mode table at
            // +0x58 unbounded (0x006414D8): undefined in the exe, and no script asks for one (every call names a GM_*
            // constant), so it is dropped here.
            // The request is filed only: the controller takes it at its next update (`World::tick`), so GetGameMode in the same run
            // still answers the old mode, and requests made in one frame collapse to the last (0x006414A0).
            let mode = m.pop_int()?;
            match GameMode::try_from(mode) {
                Ok(mode) => self.world.interface.set_game_mode(mode, false), // CALL 0x0065E511
                Err(mode) => self.log.push(format!("SetGameMode: no game mode {mode}, dropped")),
            }
            return Ok(());
        }
        if command == LOAD_CUTSCENE {
            // LoadCutscene(rCutscene, oPlayer, bPlayImmediately, aTags, aReplacements,
            // bActorsHaveWeapons): the cutscene is loaded and plays at once, in GM_CUTSCENE (5),
            // PlayCutscene doing nothing after (DAOLib dev/CUTSCENES.md); the host plays it and runs
            // its end script. oPlayer, bPlayImmediately and bActorsHaveWeapons are popped and not
            // used; each tag of aTags is the name of the actor played by the object at the same place of aReplacements, bound
            // as the cut loads (`BindObjectIdToActorByTag` 0x007E3390: `cutscene::player::bind_object_id_to_actor_by_tag`).
            // The cut's name is a resource: LoadCutscene pops it with StackPopResource (CALL 0x00A2F5F0 at 0x0066D2A3), as
            // shipped scripts push it (bhm000ar_generic_area's `bhmcs_intro.cut`, the Harrowing's intro).
            let cutscene = m.stack_pop_resource()?.to_string(); // CALL 0x00A2F5F0 at 0x0066D2A3
            m.pop()?;
            m.pop()?;
            let tags = m.pop()?;
            let objects = m.pop()?;
            m.pop()?;
            let replacements = match (tags, objects) {
                (Value::Array(_, tags), Value::Array(_, objects)) => tags
                    .to_vec()
                    .iter()
                    .zip(&objects.to_vec())
                    .filter_map(|(t, o)| match (t, o) {
                        (Value::String(t), Value::Object(o)) => Some((t.to_string(), *o)),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            self.world.ask_cutscene(cutscene, replacements);
            return Ok(());
        }
        if command == START_CHAR_GEN {
            // StartCharGen(oCreature, nMode, bImportEnabled) (0x0066B0E0, DAOLib dev/CHARGEN.md): mode 0 publishes the
            // creature as `CharGenCreature`, gives it to the creation screen (GUI screen 1) and asks for game mode 11 (character
            // creation); mode 1 gives it to the level-up screen (0x2E). The screens are the host's, which takes the request and
            // shows the one the mode's enter shows (a creation already made, as PARAGON_NEW_GAME makes one, opens none).
            let creature = m.pop_object()?;
            let mode = m.pop_int()?;
            let import_enabled = m.pop_int()? != 0;
            // Creation (mode 0) is skipped in a run started with the command line's runcutscene (EclipseGame +0x251, `CMP` at
            // 0x0066B19D), which also sets the byte tested before it (0x0066B18B): DebugOptions' SkipCharGen (ClientOptions
            // +0x5F4, the options at +0x57C and the attribute at their +0x78, registered 0 by 0x006F8A80 at 0x006F8EB9), set to
            // 1 by the options' load under +0x251 (0x005E66C5). Left: that byte as DragonAge.ini's [DebugOptions] may give
            // it (`DebugOptions::LoadFromDragonAgeIni` 0x006F9F60, whose code is not at hand; Paragon keeps DebugOptions at
            // their registered values), and the first test, EclipseGame +0x250 (0x0066B173), the `capturemovie` start's,
            // which Paragon has not.
            if mode == 0 && self.data.is_some_and(|d| d.run_cutscene_launch()) {
                return Ok(());
            }
            // No creature of that id: nothing is done (`0066b1bd` after GetCreatureById 0x005D58C0, which answers a creature
            // alone), so no screen is asked for and no import flag stored.
            if self
                .world
                .get(creature)
                .is_none_or(|c| c.kind != crate::world::state::object::ObjectType::Creature)
            {
                return Ok(());
            }
            // A level-up of a creature whose auto level-up is on (`CCCreatureStats::GetAutoLevelUp` 0x0071A1F0 at 0x0066B1E3,
            // 0 without party data) is sent AutoLevelUpMessage (0x0064DC30) to the "GUILevelUp" token's object, the level-up
            // screen, whose handler (`GUICharGenBase::HandleMessage_AutoLevelUpMessage` 0x007FCF60) delivers CHARGEN_AUTOLEVEL
            // to the module at once, inside this command (`Messages::Send` 0x004D20C0 at 0x0066B22C). Then it ends (the jump at
            // 0x0066B2C2): no screen and no mode. For the party's hero (0x0066B253) the exe also sends the online telemetry
            // ('GAME' 'LAUT', 0x0047D4D0) and records the story so far (0x00646740), neither of which Paragon keeps.
            let auto = mode == 1
                && self
                    .world
                    .interface
                    .auto_level_up
                    .get(&creature)
                    .is_some_and(|a| *a != 0);
            if auto {
                let module = self.world.module();
                let event = crate::game_modes::chargen::handle_message_auto_level_up_message(module, creature);
                self.run_event_script(module, event); // Messages::Send, CALL 0x004D20C0 at 0x0066B22C
                return Ok(());
            }
            // The import button is the creation screen's alone (0x0066B0E0: stored only for mode 0).
            if mode == 0 {
                self.world.interface.chargen_import_enabled = import_enabled;
            }
            self.world.interface.start_chargen = Some((creature, mode));
            self.log.push(format!("gui: character creation, mode {mode}"));
            // The mode's level-up byte (+0x84) is whether this is a level-up (`SETZ CL` at 0x0066B374, stored at 0x0066B377), for any
            // mode, then character creation's mode asked for, unforced (`SetGameMode(0xB, 0, 0)`, the CALL at 0x0066B38D): it
            // goes on the controller's stack and is taken where the mode allows (`Interface::takes_request_now`).
            self.world.interface.chargen.level_up = mode == 1;
            self.world.interface.set_game_mode(GameMode::CharGen, false);
            return Ok(());
        }
        if command == SHOW_START_MENU {
            // ShowStartMenu (0x0066A5A0, DAOLib dev/script_commands/game_modes.md): the game
            // unpaused (0x005DD310, SetPaused(false, false)), then SetGameMode(8) asked for, unforced; entering
            // GameModePregame (0x0064CB50) tears the module down first (0x005D6A50). The music object's byte +0x94
            // (0x0066A61D) is set to bShowCredits: "end-of-game credits", which the credits' start (0x005BBA20) plays
            // `music/_EndOfGameCredits` for (`end_credits_music`). The pregame data's scene (+4) is 62, the credits, with
            // bShowCredits, else -1 (`pregame_scene`). A pending module (g_eclipseGame+0xF0) would be loaded in
            // PREGAME's place, but only `-autologin` or command.ini writes it (0x00404B10), so a normal game always
            // takes the PREGAME path (game_modes.md "Byte and pending module"); the telemetry is not sent. The
            // credits' scene and the main menu are the host's.
            // The flag is popped only with an argument (`CMP argc,0 / JLE` at 0x0066A5DC; 0 else, 0x0066A5D4: `Functions::call`
            // puts it under a call without one); a cell that is no int fails the command with -639 (0x0066A5F2).
            let credits = m.pop_int()? != 0; // StackPopInteger, CALL 0x0066A5E9
            self.world.interface.end_credits_music = credits; // 0x0066A61D
            // `ReturnToStartMenu(credits)`, the CALL at 0x0066A633: unpaused through SetPaused, the pregame scene, and GM_PREGAME
            // filed, not switched (the controller's update takes it).
            self.world.return_to_start_menu(credits); // CALL 0x0066A633
            self.log.push(if credits {
                "gui: start menu, credits first".to_owned()
            } else {
                "gui: start menu".to_owned()
            });
            return Ok(());
        }
        if command == OPEN_INVENTORY {
            // OpenInventory(oObject, oPlayer, bCanAddItems) (0x0065FA40, DAOLib dev/PLACEABLES.md, "Containers and the
            // loot panel"; dev/script_commands/inventory.md): nothing unless oObject is an object (GetObjectById
            // 0x005D5BE0), oPlayer a creature (GetCreatureById 0x005D58C0) and oObject has an inventory (its vtable +0x34,
            // 0x00750EC0 = this+0x440 for a creature, a placeable or a store; null for the rest). A placeable (vtable
            // +0x24) gets +0x618 = !bCanAddItems, what the emptied-container check reads (loot.rs). Then
            // `GUI::ShowContainerGUIMessage(oObject, bCanAddItems != 0)` (0x0064DC00) to the GUI system: the inventory
            // (scene 8) as the container's view (0x0060C670), the host's.
            let container = m.pop_object()?;
            let player = m.pop_object()?;
            let can_add = m.pop_int()? != 0;
            let opener = self.world.get(player).is_some_and(|p| p.kind == ObjectType::Creature);
            let kind = self.world.get(container).map(|o| o.kind);
            let inventory = matches!(
                kind,
                Some(ObjectType::Creature | ObjectType::Placeable | ObjectType::Store)
            );
            if opener && inventory {
                if kind == Some(ObjectType::Placeable)
                    && let Some(o) = self.world.get_mut(container)
                {
                    o.state
                        .insert(crate::game::items::loot::CANNOT_ADD, i32::from(!can_add));
                }
                self.world.interface.open_container = Some(container);
                self.world.interface.open_container_can_add = can_add;
                // The panel's opening plays the placeable's sound (`GUIInventory::OnShow` 0x00731280 ->
                // `CCPlaceable::PlayOpenContainerSound` 0x0074C2B0).
                let sound = self
                    .world
                    .get(container)
                    .filter(|o| o.kind == ObjectType::Placeable)
                    .and_then(|o| crate::world::objects::placeables::open_container_sound(self.data, o.appearance));
                self.world.interface.open_container_sound = sound;
            }
            self.log.push("gui: inventory".to_owned());
            return Ok(());
        }
        if command == OPEN_ITEM_UPGRADE_GUI {
            // OpenItemUpgradeGUI (0x0065AC40, DAOLib dev/script_commands/stores.md): no arguments, no conditions:
            // `SetFullScreenGUIMessage("ItemUpgrade")` to the GUI system (0x0060B260: the scene by name, 0x25, GUI mode 3,
            // the scene opened), the host's.
            self.world.interface.item_upgrade_asked = true;
            self.log.push("gui: item upgrade".to_owned());
            return Ok(());
        }
        if command == OPEN_FADE_MAP {
            // OpenFadeMap (0x00665010, DAOLib dev/script_commands/arrays.md): only with a module (0x005D57E0), then
            // `ForScript_OpenFadeMap` (0x007000A0): `SetFullScreenGUIMessage("FadeMap")` (scene 0x1F, GUI mode 3), the
            // host's.
            if self.world.get(self.world.module()).is_some() {
                self.world.interface.fade_map_asked = true;
            }
            self.log.push("gui: fade map".to_owned());
            return Ok(());
        }
        if command == BEGIN_SLIDESHOW {
            // BeginSlideshow(rConversation) (0x0065DC30, DAOLib dev/script_commands/dialog.md, dev/PLOTS.md): the name cut
            // at the first '.', a conversation built from it with no participants and forced (0x0068CEE0(-1, -1, name,
            // 1)) and game mode 4 asked for with it (0x006414A0). A conversation that does not open (`Conversation::Open`
            // 0x007EF310: no name, no resource, no conversation header) makes `Create` answer null (0x0068CF81), so no data
            // is made and no mode is asked for: nothing happens and the script goes on.
            let name = m.stack_pop_resource()?; // StackPopResource, 0x0065DC7A
            let stem = name.split('.').next().unwrap_or_default().to_owned();
            self.log.push(format!("gui: slideshow {stem}"));
            let opens = self.data.is_some_and(|d| d.conversation_opens(&stem)); // `Conversation::Open` CALL 0x0068CF49
            if opens {
                self.world.interface.slideshow = Some(stem);
            }
            return Ok(());
        }
        if command == PLAY_MOVIE {
            // PlayMovie(sMovie) (0x0065ECB0, ForScript_PlayMovie 0x006DC680, DAOLib
            // dev/script_commands/cutscene.md): the name as given is queued when it is not empty
            // (`GameModeMovie::QueueMovie` 0x006DC660), and mode 10 is asked unforced whatever the name (0x006DC6CE), so an
            // empty name gives a movie mode that finds its queue empty and finishes at its first update (0x006DC200). The
            // host plays the queue (paragon's video.rs) and ends the mode as it empties (`World::leave_movie`). Not modelled:
            // the mode's no-movies byte (+0x99, ClientOptions+0x6C4 read by the constructor 0x006DC62D), under which nothing is
            // queued nor asked; the exe names that offset in no other code (a search for +0x6C4 finds the constructor alone), so no
            // ini key is known to fill it.
            // StackPopResource at 0x0065ECFB: a top cell that is no resource (an int, a string, the empty stack) fails the
            // command with -639 (`JNZ` at 0x0065ED02) before the movie is queued or the mode asked for.
            let name = m.stack_pop_resource()?.to_string(); // StackPopResource at 0x0065ECFB
            if !name.is_empty() {
                self.world.interface.movies.push(name.clone());
            }
            // Filed (ForScript_PlayMovie's `SetGameMode(10, 0)`, the CALL at 0x006DC6D0), the OnMovie ducking event played
            // (0x006DC6FD) and the not-finished byte set (0x006DC713): the controller takes the mode at its update.
            self.world.interface.play_movie(); // CALL 0x0065ED44, ForScript_PlayMovie 0x006DC680
            self.log.push(format!("gui: movie {name}"));
            return Ok(());
        }
        if command == SHOW_CRAFTING_GUI {
            // ShowCraftingGUI(nCraftingSkillID) (0x00663AB0, crafting.rs): a skill of 0 does nothing; any other is the
            // crafting scene's Skill, and the screen is opened unless it is up already (the host's).
            let skill = m.pop_int()?;
            if skill != 0 {
                self.world.interface.crafting = Some(skill);
            }
            self.log.push(format!("gui: crafting {skill}"));
            return Ok(());
        }
        if command == SHOW_SPEC_UNLOCKED_NOTIFICATION {
            // ShowSpecUnlockedNotification (0x00663B80 over `ForScript_ShowSpecUnlockedNotification` 0x00628E10): a type 11
            // notification whose text is the Classes (3) row's NameStrRef and whose icon its Icon; a row the table lacks
            // leaves both empty (the getter's failure skips the copy; no table, none).
            let class = m.pop_int()?;
            let data = self.data;
            let text = data
                .and_then(|d| d.m2da_int(CLASSES, "NameStrRef", class, ""))
                .and_then(|r| data?.string(r))
                .unwrap_or_default();
            let icon = data
                .and_then(|d| d.m2da_string(CLASSES, "Icon", class, ""))
                .unwrap_or_default();
            let kind = super::panels::approval::ALERT_SPEC_UNLOCKED;
            self.world
                .interface
                .alert_requests
                .push(crate::gui::AlertRequest::UberNotification { kind, text, icon });
            return Ok(());
        }
        if command == SHOW_AREA_UNLOCKED_NOTIFICATION {
            // ShowAreaUnlockedNotification (0x00663BD0 over `ForScript_ShowAreaUnlockedNotification` 0x00629360): a type 10
            // notification with the area name and the image as given (no lookup). A cell that is no string fails the command
            // (-639, the jumps to 0x00663C30); the image is popped only for more than 1 argument (`Functions::call` puts ""
            // under a shorter call, 0x00663C5A).
            let text = m.pop_string()?.to_string(); // StackPopString, CALL 0x00A2F4C0 at 0x00663C27
            let icon = m.pop_string()?.to_string(); // StackPopString at 0x00663C67
            let kind = super::panels::approval::ALERT_AREA_UNLOCKED;
            self.world
                .interface
                .alert_requests
                .push(crate::gui::AlertRequest::UberNotification { kind, text, icon });
            return Ok(());
        }
        if command == SHOW_CHANTERS_GUI {
            // ShowChantersGUI(nBoard): the board is built for the screen (chanters.rs).
            let board = m.pop_int()?;
            self.show_chanters(board);
            self.log.push(format!("gui: chanter's board {board}"));
            return Ok(());
        }
        if let Some(&(_, args, name)) = GUIS.iter().find(|g| g.0 == command) {
            // The first argument, where it is a name, says which (the movie, the cutscene, ...).
            let mut what = String::new();
            for i in 0..args {
                if let (0, Value::String(s) | Value::Resource(s)) = (i, m.pop()?) {
                    what = s.to_string();
                }
            }
            self.log.push(if what.is_empty() {
                format!("gui: {name}")
            } else {
                format!("gui: {name} {what}")
            });
            return Ok(());
        }
        if SOUNDS.contains(&command) {
            return self.sound_function(m, command);
        }
        if command == SET_DEATH_HINT {
            let hint = m.pop_int()?; // CALL 0x00A2F3C0 at 0x00660DF7
            let table = m.pop_int()?; // CALL 0x00A2F3C0 at 0x00660E32 (205 for a shorter call: `Functions::call`)
            if let Some(strref) = self.data.and_then(|d| set_death_hint(d, table, hint)) {
                self.world.interface.death_hint = Some(strref);
            }
            return Ok(());
        }
        if command == SHOW_DEATH_SCREEN {
            // ShowDeathScreen(bCaptured) (0x00660D60, DAOLib dev/script_commands/spells_combat.md): CapturedOnDeath is
            // 1 alone, then the game mode dead (2) always; the screen is the host's (GameModeDead shows GUIDeath).
            let captured = m.pop_int()? == 1;
            self.world.interface.captured_on_death = captured;
            // Filed (SHOWDEATHSCREEN's `SetGameMode(2, 0)`, the CALL at 0x00660DB1).
            self.world.interface.set_game_mode(GameMode::Dead, false); // CALL 0x00660DB1
            self.log
                .push(format!("gui: death screen{}", if captured { ", captured" } else { "" }));
            return Ok(());
        }
        // SaveGamePostCampaign (COMMAND_SAVEGAMEPOSTCAMPAIGN 832: `00677f76 PUSH 0x660be0 / PUSH 0x340` in
        // InitializeCommands 0x00675210), 0x00660BE0: pops nothing; builds a SaveGameMessage (slot -1, kind 3, empty name)
        // and sends it through `ClientExoApp+0x150` (Messages::Send 0x004D20C0) to the save proxy, whose handler
        // (SaveLoadProxy::HandleMessage_SaveGameMessage 0x006D1C60) begins the save with `CClientExoApp::BeginSave`.
        // Kind 3 passes the controller's gate (`save_allowed`); the host carries it out.
        if command == SAVE_GAME_POST_CAMPAIGN {
            self.world.interface.post_campaign_save_asked = true;
            return Ok(());
        }
        if command == DO_AUTO_SAVE {
            // DoAutoSave (0x00660B20, DAOLib dev/script_commands/players.md): nothing popped, 0 returned; with the options'
            // AutoSave on a SaveGameMessage (slot -1, kind 1: autosave, empty name) goes straight to the save proxy
            // (Messages::Send), which asks the mode controller at once (0x006CB740, `may_autosave`: refused only around
            // loading) and writes later. The setting is the host's; it takes the request (`take_autosave`), tests it and
            // picks the slot (players.md "The slot and the gates").
            if may_autosave(self.world) {
                self.world.interface.autosave_asked = true;
            }
            return Ok(());
        }
        if command == SHOW_PARTY_PICKER_GUI {
            // ShowPartyPickerGUI (0x006635E0, DAOLib dev/script_commands/inventory.md "Which modes take it", corrected
            // 2026-10-23): ShowPartyPickerMessage always goes to the mode at index 0 (explore), whatever the mode, whose
            // handler (0x007183A0) only asks SetGameMode(12, 0, 0), with no test of the mode: taken at once from explore,
            // combat or GUI, and under a conversation or a cutscene (not interruptible) it waits until they end (`GameModeController::TakeRequest` 0x00640C60: a mode that is neither a base mode, finished nor interruptible takes no request, 0x00640CAE; a conversation's and a cutscene's modes override neither).
            // Filed here (CALL 0x007183B1); the controller's update takes it, and the host's party picker runs its enter.
            self.world.interface.set_game_mode(GameMode::PartyPicker, false); // CALL 0x007183B1
            self.log.push("gui: party picker".into());
            return Ok(());
        }
        if command == OPEN_STORE {
            // OpenStore (0x0065A8B0, DAOLib dev/script_commands/stores.md): a store object alone
            // is sent OpenStoreMessage (handler `Store::HandleMessage_OpenStoreMessage` 0x007EB9D0: binds the object to the
            // data tree's `Store` token, then SetFullScreenGUI `Store`), which opens the full-screen GUI `Store` (GUI mode, which
            // pauses) over it; anything else nothing. The GUI, its prices and its buying and
            // selling are the host's.
            let store = m.pop_object()?;
            if self.world.get(store).is_some_and(|o| o.kind == ObjectType::Store) {
                self.world.interface.store = Some(store);
                self.log.push("gui: store".into());
            }
            return Ok(());
        }
        if command == SET_PARTY_PICKER_STAGE {
            // SetPartyPickerStage (0x0065F8F0, DAOLib dev/script_commands/plotman.md): the stage
            // area's name, then the table's, into the module, unchecked (`CCModule::SetSharedCharAreaName` 0x00652370 and
            // `SetSharedChar2DAName` 0x006523D0; the picker reads the table back by `GetPartyPicker` 0x0062EE20). The party picker's GUI
            // and stage are the host's.
            let area = m.pop_string()?.to_string();
            let table = m.pop_string()?.to_string();
            self.world.interface.party_picker_area = area;
            self.world.interface.party_picker_table = table;
            return Ok(());
        }
        if command == SET_STORY_PLOT {
            // SetStoryPlot (0x00663DA0, plotman.md): the plot's resref, by GUID or resref, as the
            // journal's story plot (`Journal::SetStoryPlot` 0x0064DBA0, CALL at 0x00663E4F); "" for a plot not known
            // (`ForScript_GetPlotResRef` 0x0075F070 leaves its string empty), which clears it. A cell that is no string
            // fails the command (-639, `JNZ` at 0x00663DF3 not taken). Nothing is stored without a party (`GetParty`
            // 0x005D57C0, `JZ` at 0x00663E1A) or a journal, the module's (`GetJournal` 0x005D5810 null without a
            // module, `JZ` at 0x00663E31).
            let plot = m.pop_string()?; // StackPopString, CALL 0x00A2F4C0 at 0x00663DEC
            let party = crate::game::party::membership::get_party(self.world); // CALL 0x005D57C0 at 0x00663E13
            let journal = self.world.get(self.world.module()).is_some(); // CALL 0x005D5810 at 0x00663E28
            if party.is_none() || !journal {
                return Ok(());
            }
            let resref = self.plot(&plot).map(|p| p.resref.clone()).unwrap_or_default(); // CALL 0x0075F070 at 0x00663E48
            self.world.interface.story_plot = resref;
            return Ok(());
        }
        if command == SET_LOC_NAME {
            // SetLocName (0x00664440, DAOLib dev/script_commands/bio_appearance.md): the object's
            // name attribute (+0xD4) given the string id with its text empty, so a name SetName
            // gave it is gone; the strref is not checked. Nothing for no object. GetNameStrref (838,
            // 0x00669370) reads the dword at +4 of the +0xD4 attribute, the strref of the same attribute (SetLocName's slot +0x130, 0x00699F80, writes
            // the name attribute at object+0xD4: DAOLib bio_appearance.md, checked).
            let o = m.pop_object()?;
            let id = m.pop_int()?;
            if let Some(x) = self.world.get_mut(o) {
                x.strings.remove("name");
                x.state.insert("name_strref", id);
                self.world.interface.names.insert(o, id);
            }
            return Ok(());
        }
        if self.world_map_command(command, m)? {
            return Ok(());
        }
        if command == DEBUG_CONSOLE_COMMAND {
            // DEBUG_ConsoleCommand (0x0064E990): the console's Execute (slot 4, 0x008425C0) with the flag 0, its answer
            // pushed.
            let line = m.pop_string()?;
            let answer = self.console_command(&line)?;
            m.push(Value::String(Arc::from(answer)));
            return Ok(());
        }
        if command == SHOW_FLOATY_ICON {
            // ShowFloatyIcon (oCreature, sIconName), 0x00662DB0: a creature's only (`GetCreatureById`), the icon floaty
            // replaced by the layer (`ShowFloatyIcon` 0x0063FCF0).
            let creature = m.pop_object()?;
            let icon = m.pop_string()?;
            if self.world.get(creature).is_some_and(|o| o.kind == ObjectType::Creature) {
                self.world.interface.floaties.push(FloatyRequest::Icon {
                    creature,
                    icon: icon.to_string(),
                });
            }
            return Ok(());
        }
        if command == SET_CAN_LEVEL_UP {
            // SetCanLevelUp (0x00662EA0): the flag argument is popped (where the call has it: `Functions::call`) and unused; the creature's flag (+0xB84, GetCanLevelUp and
            // the quickbar's PortraitLevelUp) is worked out from its points by `CCCreature::UpdateCanLevelUp` (0x006ACA10).
            let o = m.pop_object()?;
            m.pop_int()?;
            crate::world::properties::update_can_level_up(self.world, o);
            return Ok(());
        }
        let ui = &mut self.world.interface;
        match command {
            // GetStringByStringId 0x00650680: handler (DAOLib dev/script_commands)
            GET_STRING_BY_STRING_ID => {
                let id = m.pop_int()?;
                let s = self.data.and_then(|d| d.string(id)).unwrap_or_default();
                m.push(Value::String(Arc::from(s)));
            }
            DISPLAY_FLOATY_MESSAGE => {
                // DisplayFloatyMessage (oCreature, sMessage, nStyle, nColour, nDuration), 0x00662180: popped in that
                // order, the duration only with five arguments (0.0 else, 0x006621C8: `Functions::call` puts it under a shorter
                // call; the compiler always pushes five). A failed pop fails the command (-639, 0x006621FF). The object resolved
                // (0x00662281), the 50 m range (0x007C4AE0) and the object's handler are `FloatyLayer::requests_taken`'s
                // (`FloatyRequest`).
                let object = m.pop_object()?;
                let text = m.pop_string()?;
                let style = m.pop_int()?;
                let colour = m.pop_int()? as u32;
                let duration = m.pop_float()?;
                self.log.push(format!("floaty: {text}"));
                ui.floaties.push(FloatyRequest::Message {
                    object,
                    text: text.to_string(),
                    style,
                    colour,
                    duration,
                });
            }
            // DisplayPortraitMessage 0x00661F40: handler (DAOLib dev/script_commands)
            DISPLAY_PORTRAIT_MESSAGE => {
                // DisplayPortraitMessage (oPlayerCreature, sMessage, nColour), 0x00661F40: the message "<object id> <colour>
                // <text>" (the id and the colour in decimal) sent as an InvokeCallbackMessage for the movie "Portraits" and
                // `SharedLibrary.Portrait.DisplayPortraitMessage` (0x00662050) to the GUI system (`[ClientExoApp+0x158]`), whose
                // handler runs it with the rest of the line as its one string argument (the GUI system's InvokeCallback handler; the host takes
                // `movie_calls`).
                let object = m.pop_object()?;
                let text = m.pop_string()?;
                let colour = m.pop_int()?; // StackPopInteger, called at 0x00662008
                self.log.push(format!("portrait: {text}"));
                ui.movie_calls.push(Invoke {
                    argument: Some(format!("{object} {colour} {text}")),
                    ..Invoke::new("portraits", "SharedLibrary.Portrait", "DisplayPortraitMessage")
                });
            }
            DISPLAY_STATUS_MESSAGE => {
                // DisplayStatusMessage (sMessage, nColour), 0x006623E0: the floaty layer's status line (0x0063C260).
                let text = m.pop_string()?;
                let colour = m.pop_int()? as u32;
                self.log.push(format!("status: {text}"));
                ui.display_status_message(&text, colour); // slot 0x5C of the GUI system, called at 0x00662482
            }
            SHOW_POPUP => {
                // ShowPopup(nMessageStrRef, nPopupType, oOwner, bShowInputField, nDefaultInputStrRef) (0x00663810,
                // DAOLib dev/script_commands/inventory.md): type 0 shows nothing; any other is queued for the host's popup
                // layer, which answers it with EVENT_TYPE_POPUP_RESULT on the module (`Popup`). The box's buttons are
                // `panels::popup::show_popup_buttons`, built as the host shows it. A cell of another kind fails the
                // command (-639, the jumps to 0x0066385F); the flag is any non-zero (`SETNZ` at 0x00663921).
                // Left: the flag and the default popped only for 4 and 5 arguments (0x0066389A, 0x006638B7: the
                // compiler pushes all five); the popups table (207, `FindTable` at 0x006638EC) null at 0x006638F5,
                // which no install lacks; and the GUI system's null test (0x00663A56): it is there while a script runs.
                let message = m.pop_int()?;
                let kind = m.pop_int()?;
                let owner = m.pop_object()?;
                let input = m.pop_int()? != 0;
                let default_input = m.pop_int()?;
                let text = self
                    .data
                    .and_then(|d| d.string(message))
                    .unwrap_or_else(|| message.to_string());
                self.log.push(format!("popup: {text}"));
                if kind != 0 {
                    ui.popups.push(Popup {
                        message,
                        kind,
                        owner,
                        input,
                        default_input,
                        notice: None,
                        argument: None,
                    });
                }
            }
            // ReadIniEntry 0x00674E90 (DAOLib dev/script_commands/item_prop.md): the heading, then the value label popped.
            // The heading OnlineOptions (an ordinal, case-sensitive compare, 0x004C0E50 at 0x00674FAB) answers "Access Denied"
            // without reading. Any other heading reads DragonAge.ini (the host's `ini_value`, ReadIniString 0x004E1BF0): a
            // missing or empty value, one of exactly 254 or 255 characters (0x004E1C66, 0x004E1C6E) and one equal to
            // "(UNASSIGNED)" (the string at [0x00BF4890], compared at 0x004E1C8B) all answer "". Last (0x006750C0 to
            // 0x006750F2), a run started with the command line's runcutscene (EclipseGame +0x251, set by
            // ProcessCommandLineOption 0x00404ED5) answers "1" (0x00AE8078) for ("DebugOptions", "SkipCharGen"), both
            // compared without case (WideEqualNoCase folds A to Z only).
            READ_INI_ENTRY => {
                let heading = m.pop_string()?;
                let label = m.pop_string()?;
                let text = if &*heading == "OnlineOptions" {
                    "Access Denied".to_owned()
                } else if self.data.is_some_and(|d| d.run_cutscene_launch())
                    && heading.eq_ignore_ascii_case("DebugOptions")
                    && label.eq_ignore_ascii_case("SkipCharGen")
                {
                    "1".to_owned()
                } else {
                    self.data
                        .and_then(|d| d.ini_value(&heading, &label))
                        // ReadIniString 0x004E1BF0 fails on a count of 0xFF (CMP at 0x004E1C66) or 0xFE (0x004E1C6E).
                        .filter(|v| !matches!(v.encode_utf16().count(), 0xFE | 0xFF) && v != "(UNASSIGNED)")
                        .unwrap_or_default()
                };
                m.push(Value::String(Arc::from(text.as_str())));
            }
            // SetTrainingMode (0x006636F0): the int popped (a cell that is no int fails the command, -639: `JNZ` at
            // 0x0066370A), then `ForScript_SetTrainingMode` on the module's tutorial control (CALL 0x00692E90 at 0x00663751)
            // only with a module (`GetModule` 0x005D4FC0 null, the jump at 0x00663726: nothing). The control's own null test
            // (0x0066373A) is left: the control here is a value of the world's interface, always there. It answers 0.
            SET_TRAINING_MODE => {
                let mode = m.pop_int()?; // StackPopInteger, CALL 0x00A2F3C0 at 0x00663703
                if self.world.get(self.world.module()).is_some() {
                    self.set_training_mode(mode)?; // CALL 0x00692E90 at 0x00663751
                }
            }
            // GetCanLevelUp (0x0066B8A0): the creature's level-up byte (+0xB84, `UpdateCanLevelUp` 0x006ACA10's) as 0 or 1
            // (`MOVZX` at 0x0066B8DE), 0 for an id `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066B8D1) does not answer as a
            // creature, one destroyed whose id the flag's set still holds too. A cell that is no object fails the command
            // (`JNZ` at 0x0066B8B2 not taken). Left: the failed pop's code, -638 here (0x0066B8B4) where other handlers give
            // -639: a failed pop is an `Err` with no code and aborts the script alike for either; and the push's failure
            // (-639, 0x0066B8ED..0x0066B8F6), the VM stack unable to grow: `Machine::push` grows a `Vec` and cannot fail.
            GET_CAN_LEVEL_UP => {
                let o = m.pop_object()?; // StackPopObject, CALL 0x00A2F6D0 at 0x0066B8AB
                let creature = self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature); // CALL 0x005D58C0 at 0x0066B8CA
                let ui = &self.world.interface;
                m.push(Value::Int((creature && ui.can_level_up.contains(&o)).into())); // StackPushInteger, CALL 0x00A2D650 at 0x0066B8E8
            }
            // GetAutoLevelUp (0x0066B980): the party data's attribute (`CCCreatureStats::GetAutoLevelUp` 0x0071A1F0, called at
            // 0x0066B9CC), 0 for an id `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066B9B9) does not answer as a creature and
            // for a creature without party data (+0x1B4 null, the `JZ` at 0x0071A1F8; the quick bars here), whatever value was
            // kept for the id. A cell that is no object fails the command (-639, `JNZ` at 0x0066B99A not taken).
            // Left: the null test on the creature's stats (`SmartData::Attribute::Get` 0x0053CC40 of +0x7C4, the `JZ` at
            // 0x0066B9C8): a creature here always has its stats, they are the `Object`'s own fields; and the push's failure
            // (-639, 0x0066B9DF..0x0066B9E8), the VM stack unable to grow: `Machine::push` grows a `Vec` and cannot fail.
            GET_AUTO_LEVEL_UP => {
                let o = m.pop_object()?; // StackPopObject, CALL 0x00A2F6D0 at 0x0066B993
                let creature = self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature); // CALL 0x005D58C0 at 0x0066B9B2
                let ui = &self.world.interface;
                let auto = if creature && ui.quickbars.contains_key(&o) {
                    ui.auto_level_up.get(&o).copied().unwrap_or(0) // CALL 0x0071A1F0 at 0x0066B9CC
                } else {
                    0
                };
                m.push(Value::Int(auto)); // StackPushInteger, CALL 0x00A2D650 at 0x0066B9DA
            }
            // SetPartyPickerGUIStatus 0x00663660: handler (DAOLib dev/script_commands)
            SET_PARTY_PICKER_GUI_STATUS => ui.party_picker = m.pop_int()?,
            // GetPartyPickerGUIStatus 0x006636B0: handler (DAOLib dev/script_commands)
            GET_PARTY_PICKER_GUI_STATUS => m.push(Value::Int(ui.party_picker)),
            SET_MAP_PIN_STATE => {
                // SetMapPinState (0x0065ED90, `CCWayPoint::ForScript_SetMapPinState` 0x007C4930, DAOLib dev/script_commands/waypatches.md): a
                // waypoint's MapNoteEnabled, any non-zero as 1; anything not a waypoint, nothing.
                // Whether the map shows it (the engine's shown-pins list: HasMapNote set, in the
                // player's area) is the map's to judge.
                let pin = m.pop_object()?;
                let on = m.pop_int()? != 0;
                // The waypoint's own MapNoteEnabled (+0x444), which the area's placing and a save set as it loads.
                if let Some(o) = self.world.get_mut(pin).filter(|o| o.kind == ObjectType::Waypoint) {
                    o.state.insert("map_note_enabled", on.into());
                }
            }
            GET_MAP_PIN_STATE => {
                // GetMapPinState (0x0065EE00, waypatches.md): a waypoint's MapNoteEnabled as set,
                // else its template's ("map_note_enabled" where the host gives it, else 0); -1 for
                // anything not a waypoint.
                let pin = m.pop_object()?;
                let v = match self.world.get(pin).filter(|o| o.kind == ObjectType::Waypoint) {
                    None => -1,
                    Some(o) => o.state.get("map_note_enabled").copied().unwrap_or(0),
                };
                m.push(Value::Int(v));
            }
            // UnlockAchievementByID 0x00651BE0 (0x0047DAC0): one record serves the id and the name, the table's row and its
            // `AchievementID`; a row with no name cannot unlock (`unlock_achievement_by_index`).
            UNLOCK_ACHIEVEMENT_BY_ID => {
                let id = m.pop_int()?;
                unlock_achievement_by_index(ui, self.data, id); // CALL 0x0047DAC0 at 0x00651CB0
            }
            GET_HAS_ACHIEVEMENT_BY_ID => {
                let id = m.pop_int()?;
                m.push(Value::Int(ui.achievements.contains(&id).into()));
            }
            // IncrementAchievementCountByID 0x00651E20 (ForScript_IncrementAchievementCountByID 0x0047EB30: adds to record `index` (0x124 bytes each) count +0x114 and, once it reaches the record's target +0x110, pins it there and, if not yet unlocked (+0x10C), unlocks it with `UnlockAchievementByIndex`; a bad index does nothing). The records and their targets are those the offline achievements' initialiser makes of achievements.gda (below).
            INCREMENT_ACHIEVEMENT_COUNT_BY_ID => {
                // The threshold is achievements.gda's `UnlockedAt`, which `InitializeOfflineAchievements` 0x00486B80 reads into
                // the record (column 0xE43D219B; 1 where the cell is empty, -1 where it is below 0: `achievement_target`): on reaching it the count is held there and, if the
                // record was not unlocked, it is (`UnlockAchievementByIndex` 0x0047DAC0) and the command answers TRUE; else FALSE.
                // An id from 0 to the table's largest has a record (the array is sized to the largest id plus one); one with
                // no row holds the default `Achievement` (target `FIRST_ACHIEVEMENT_TARGET`, count 0, not unlocked), which counts and unlocks as the
                // rest (the call at 0x00651E72). Ids above the largest, or negative, have none: FALSE, no state. With no tables
                // the count is only kept.
                let id = m.pop_int()?;
                let by = m.pop_int()?;
                let threshold = self.data.map(|d| {
                    if d.m2da_string(ACHIEVEMENTS, "AchievementID", id, "").is_some() {
                        Some(achievement_target(d, id))
                    } else {
                        largest_achievement_id(d)
                            .filter(|&largest| (0..=largest).contains(&id))
                            .map(|_| FIRST_ACHIEVEMENT_TARGET)
                    }
                });
                let unlocked = match threshold {
                    Some(None) => false,
                    threshold => {
                        let count = ui.achievement_counts.entry(id).or_default();
                        *count = count.wrapping_add(by); // `ADD [EAX + 0x114], ECX` at 0x0047EB8B
                        match threshold.flatten() {
                            Some(t) if *count >= t => {
                                *count = t;
                                // TRUE where the record was not unlocked before (+0x10C read at 0x0047EB79), whether or
                                // not the unlock takes (a record with no name stays locked and answers TRUE again).
                                let was_locked = !ui.achievements.contains(&id);
                                if was_locked {
                                    unlock_achievement_by_index(ui, self.data, id); // CALL 0x0047DAC0 at 0x0047EBDF
                                }
                                was_locked
                            }
                            _ => false,
                        }
                    }
                };
                m.push(Value::Int(unlocked.into()));
            }
            // UnlockAchievement 0x00651BE0 (0x0047D7C0): the record whose name is the string (exact), the same record
            // `UnlockAchievementByID` unlocks; no such record, nothing. With no tables the name alone is kept.
            UNLOCK_ACHIEVEMENT => {
                let name = m.pop_string()?;
                match self.data {
                    None => {
                        ui.achievement_names.insert(name.to_string());
                    }
                    Some(d) => {
                        if let Some(id) = achievement_id(d, &name) {
                            ui.unlock_achievement(id, name.to_string());
                        }
                    }
                }
            }
            // GetHasAchievement 0x00651CF0: `OnlineFeatures::HasAchievementByName` 0x0047A610.
            GET_HAS_ACHIEVEMENT => {
                let name = m.pop_string()?;
                m.push(Value::Int(ui.has_achievement_by_name(self.data, &name).into()));
            }
            // SetCheatUsedFlag 0x00665890 (ForScript_SetCheatUsedFlag 0x00643570: the save's version struct's field 0x3E87 set to 1 when the struct has it). Kept here; the host's save writer is to write it (the VERS struct's cheat byte).
            SET_CHEAT_USED_FLAG => ui.cheat_used = true,
            // ToggleGamePause (0x0066A7A0): `SetPaused(bPause != 0, 0)` (0x0066A7EB, 0x0066A7F8) when the top cell is an int;
            // a pop that fails (`StackPopInteger` 0x00A2F3C0 answers 0 and pops nothing for a cell that is no int, or an empty
            // stack: `JNZ` at 0x0066A7B2 not taken) does not fail the command but toggles, `SetPaused(!paused, 0)` (the pause
            // byte read at 0x0066A7C2, `SETZ` at 0x0066A7C9). Either way it answers 0, a training mode's refusal included.
            TOGGLE_GAME_PAUSE => {
                let paused = match m.stack().last().and_then(Value::int) {
                    Some(_) => m.pop_int()? != 0, // StackPopInteger, CALL 0x0066A7AB
                    None => !self.world.paused(), // CALL 0x00838210 at 0x0066A7C2
                };
                self.world.set_paused(paused); // CALL 0x005D6740
            }
            // GetTime: the timer's running total in seconds (the scripts' AI timers count seconds). A load leaves it
            // alone (`WorldTimer::Load` sets the day and ms offsets, not the total: DAOLib dev/SAVES.md).
            // GetTime 0x00653C50: handler (DAOLib dev/script_commands)
            GET_TIME => m.push(Value::Int(self.world.now as i32)),
            // GetPlayTime: this playthrough's seconds, from the save's time played. `ForScript_GetPlayTime` 0x0069D340 adds
            // each call the whole seconds the frame clock has moved since the last call (a truncation per call), so its total can
            // be up to a second behind this one, which truncates the sum.
            // GetPlayTime 0x00666B40 (ForScript_GetPlayTime 0x0069D340: the frame clock's whole seconds, the change since its last reading added to the running total). Each reading's added change telescopes to the clock's whole seconds now less those at the sample the reset or load took (`World::set_clocks`, `reset_play_time`), which is what truncating `play_time` gives.
            GET_PLAY_TIME => m.push(Value::Int(self.world.play_time() as i32)),
            // GetPRCEnabled (0x0066D6D0, DAOLib dev/script_commands/item_prop.md): the add-in of that UID
            // (exactly as given) installed, enabled and authorised. Here: installed, enabled in AddIns.xml and its
            // content readable (core's Index::Whole), Paragon's stand-in for "authorised": an add-in whose archives
            // can't be read can't be played. "" or an unknown UID: 0.
            GET_PRC_ENABLED => {
                let uid = m.pop_string()?;
                let whole = !uid.is_empty() && self.data.is_some_and(|d| d.addin_whole(&uid));
                m.push(Value::Int(whole.into()));
            }
            // LinkAreaMiniMaps (`CCModule::ForScript_LinkAreaMiniMaps` 0x00602AF0): each call appends the pair as given
            // to the module's list (+0x340, 0x00602B24 copies the two strings, 0x00602B38 pushes without a search) and the
            // script gets TRUE (0x00602B4E); the host reads the pairs as an area loads, for the explored ground to be shared.
            // LinkAreaMiniMaps 0x0065F7C0: handler (DAOLib dev/script_commands)
            LINK_AREA_MINI_MAPS => {
                let a = m.pop_string()?;
                let b = m.pop_string()?;
                self.world.interface.minimap_links.push((a.to_string(), b.to_string()));
                m.push(Value::Int(1));
            }
            // CreatePool (0x006598D0, DAOLib dev/script_commands/objects.md): the pool in the area of the controlled
            // creature (`Functions::create_pool`). A failed pop fails the command (-639, 0x00659937); with no controlled
            // creature, or one whose area is no area, `CCArea::CreatePool` is not called and the script gets FALSE
            // (`JZ` at 0x00659965).
            CREATE_POOL => {
                let template = m.stack_pop_resource()?; // StackPopResource, 0x0065991D
                let size = m.pop_int()?; // StackPopInteger, 0x0065994D
                let area = crate::game::party::selection::get_controlled_creature_area(self.world); // CALL 0x005D6B30 at 0x0065995C
                let made = area.is_some_and(|area| self.create_pool(area, &template, size)); // CALL 0x00687410 at 0x00659981
                m.push(Value::Int(made.into())); // StackPushInteger, 0x00659992
            }
            // ShowTutorial 0x00651780: handler (DAOLib dev/script_commands)
            SHOW_TUTORIAL => {
                let id = m.pop_int()?;
                self.log.push(format!("tutorial: {id}"));
            }
            // SetMapPatchState, GetMapPatchState: the exe registers a null function for 649 and
            // 650 (as COMMAND_SETAREAPROPERTIES and COMMAND_SETMAXITEMSTACKSIZE), so its
            // ExecuteCommand (0x0064DD60) answers -642 before popping anything and the calling
            // script aborts, whatever the arguments (DAOLib dev/script_commands/waypatches.md).
            // No shipped script calls them; there are no map patches.
            SET_MAP_PATCH_STATE | GET_MAP_PATCH_STATE => {
                return Err(format!(
                    "script function {command} has no implementation in the game (-642): the script aborts"
                ));
            }
            // GetPlayerMapPatch, GetPlayerMapPin: the nth object of the tag, the one player's
            // areas being the world's.
            GET_PLAYER_MAP_PATCH | GET_PLAYER_MAP_PIN => {
                m.pop_object()?;
                let tag = m.pop_string()?;
                let nth = m.pop_int()?;
                let found = usize::try_from(nth).ok().and_then(|n| self.world.by_tag(&tag, n));
                m.push(Value::Object(found.unwrap_or(OBJECT_INVALID)));
            }
            // GetAchievementCountByID 0x00666810: handler (DAOLib dev/script_commands)
            GET_ACHIEVEMENT_COUNT_BY_ID => {
                let id = m.pop_int()?;
                m.push(Value::Int(ui.achievement_counts.get(&id).copied().unwrap_or(0)));
            }
            // GetPlatform: PLATFORM_PC.
            // GetPlatform 0x00651AB0: handler (DAOLib dev/script_commands)
            GET_PLATFORM => m.push(Value::Int(1)),
            // GetOnlineStatistic: no online services; nothing counted.
            // GetOnlineStatistic 0x00652050 (ForScript_GetOnlineStatistic 0x00480980: asks the service, only with the online layer on; the answer comes back later by a callback): nothing here, 0.0.
            GET_ONLINE_STATISTIC => {
                m.pop_string()?;
                m.pop_int()?;
                m.push(Value::Float(0.0));
            }
            // BuyDownload, IsPRC: no DLC store to send to, no add-in loaded; FALSE.
            // BuyDownload 0x00666B80: handler (DAOLib dev/script_commands)
            BUY_DOWNLOAD => {
                m.pop_string()?;
                m.push(Value::Int(0));
            }
            // IsPRC 0x00652260: handler (DAOLib dev/script_commands)
            IS_PRC => {
                m.pop_string()?;
                m.pop_int()?;
                m.push(Value::Int(0));
            }
            // GetGraphicsDetailLevel: the host's option.
            GET_GRAPHICS_DETAIL_LEVEL => m.push(Value::Int(self.world.interface.graphics_detail_level)),
            // The options the host sets (DragonAge.ini): GetAutoPauseCombatStatus 0x0065E520, GetShowSpecialMoveFloaties
            // 0x00666340 and GetGamePlotAssist 0x00666B10 read them from ClientOptions.
            GET_AUTO_PAUSE_COMBAT_STATUS => m.push(Value::Int(self.world.interface.auto_pause_combat.into())),
            GET_SHOW_SPECIAL_MOVE_FLOATIES => {
                m.push(Value::Int(self.world.interface.show_special_move_floaties.into()))
            }
            GET_GAME_PLOT_ASSIST => m.push(Value::Int(self.world.interface.plot_assist)),
            // Debug helpers off (GetDebugHelpersEnabled 0x00653C30: always 0).
            GET_DEBUG_HELPERS_ENABLED => m.push(Value::Int(0)), // StackPushInteger, 0x00653C38
            // IsPRCAvailable (0x0066D930): 1 where the add-in manager lists any add-in (the vector's size over 0x2A4 above 0:
            // 0x0066D97B, `SETG` at 0x0066D97E, answered at 0x0066D9C8..0x0066D9D2), else the online features' list (+0x6D1C, 0x1D0 an
            // entry: 0x0066D99B..0x0066D9C0). That list is filled over the network by the store's offers; Paragon makes no such
            // connection, so it lists none and only the add-ins count.
            IS_PRC_AVAILABLE => {
                let listed = self.data.is_some_and(|d| d.addin_count() > 0); // the manager's list, CALL 0x0066D955
                m.push(Value::Int(listed.into())); // StackPushInteger, CALL 0x0066D9DF
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// `ScriptCommand::PlayOrStopMusic` (0x0065CFD0), PlayMusic's and StopMusic's one handler: the name popped as a string
/// (StackPopString, CALL 0x00A2F4C0 at 0x0065D01A), a cell that is no string (a resource's included) or an empty stack
/// failing the command with -639 (0x0065D034). Then only `SoundManager::Get` (0x005B9020), its answer unused, and 0: no music
/// is played or stopped (DAOLib sounds.md); music is the area's and its music-volume triggers'.
fn play_or_stop_music(m: &mut Machine) -> Result<(), String> {
    m.pop_string()?; // StackPopString, CALL 0x00A2F4C0 at 0x0065D01A
    Ok(())
}

/// The arguments the interface and meta functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
        return Some(args);
    }
    if let Some(&(_, args, _)) = GUIS.iter().find(|g| g.0 == command) {
        return Some(args);
    }
    Some(match command {
        SAVE_GAME_POST_CAMPAIGN => 0, // SaveGamePostCampaign (registered in InitializeCommands 0x00675210)
        GET_MAX_LEVEL
        | GET_PARTY_PICKER_GUI_STATUS
        | DO_AUTO_SAVE
        | SHOW_PARTY_PICKER_GUI
        | OPEN_PRIMARY_WORLD_MAP
        | OPEN_FADE_MAP
        | CLOSE_PRIMARY_WORLD_MAP
        | WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER
        | SET_CHEAT_USED_FLAG
        | GET_TIME
        | GET_PLAY_TIME
        | GET_DEBUG_HELPERS_ENABLED
        | GET_GRAPHICS_DETAIL_LEVEL
        | GET_AUTO_PAUSE_COMBAT_STATUS
        | GET_SHOW_SPECIAL_MOVE_FLOATIES
        | GET_GAME_PLOT_ASSIST
        | IS_PRC_AVAILABLE
        | GET_PLATFORM
        | RESET_ATMOSPHERE
        | REVEAL_CURRENT_MAP => 0,
        // StartCharGen
        START_CHAR_GEN => 3,
        // OpenStore, StopSound, PlaySoundObject, StopSoundObject, SetMusicIntensity, SetZoomLevel
        OPEN_STORE | STOP_SOUND | PLAY_SOUND_OBJECT | STOP_SOUND_OBJECT | SET_MUSIC_INTENSITY | SHOW_DEATH_SCREEN
        | SET_ZOOM_LEVEL => 1,
        // PlaySound, SetMusicVolumeStateByTag, SetPartyPickerStage
        PLAY_SOUND | SET_MUSIC_VOLUME_STATE_BY_TAG | SET_PARTY_PICKER_STAGE | SET_DEATH_HINT => 2,
        SET_SOUND_SET => 2,  // SetSoundSet
        PLAY_SOUND_SET => 3, // PlaySoundSet
        GET_STRING_BY_STRING_ID
        | DEBUG_CONSOLE_COMMAND
        | SET_GAME_MODE
        | SET_TRAINING_MODE
        | SET_STORY_PLOT
        | GET_CAN_LEVEL_UP
        | GET_AUTO_LEVEL_UP
        | SET_PARTY_PICKER_GUI_STATUS
        | GET_MAP_PIN_STATE
        | SET_WORLD_MAP_PRIMARY
        | SET_WORLD_MAP_SECONDARY
        | SET_WORLD_MAP_GUI_STATUS
        | UNLOCK_ACHIEVEMENT_BY_ID
        | GET_HAS_ACHIEVEMENT_BY_ID
        | UNLOCK_ACHIEVEMENT
        | GET_HAS_ACHIEVEMENT
        | SET_GAME_COMPLETION_PERCENTAGE
        | TOGGLE_GAME_PAUSE
        | GET_PRC_ENABLED
        | SHOW_TUTORIAL
        | GET_MAP_PATCH_STATE
        | GET_ACHIEVEMENT_COUNT_BY_ID
        | BUY_DOWNLOAD
        | CLOSE_QUEST_GROUP
        | REMOVE_QUEST
        | LOG_STORY_EVENT
        | PLAY_MUSIC
        | STOP_MUSIC
        | SHOW_SPEC_UNLOCKED_NOTIFICATION => 1,
        ENABLE_WEAPON_TRAIL
        | READ_INI_ENTRY
        | DISPLAY_STATUS_MESSAGE
        | SET_CAN_LEVEL_UP
        | SET_AUTO_LEVEL_UP
        | SET_MAP_PIN_STATE
        | SET_WORLD_MAP_PLAYER_LOCATION
        | INCREMENT_ACHIEVEMENT_COUNT_BY_ID
        | SET_LOC_NAME
        | ACTIVATE_SOUND_BY_TAG
        | LINK_AREA_MINI_MAPS
        | CREATE_POOL
        | GET_QUICKSLOT
        | SET_MAP_PATCH_STATE
        | SET_WORLD_MAP_LOCATION_LOC_NAME
        | GET_ONLINE_STATISTIC
        | IS_PRC
        | SET_QUICKSLOT_BAR
        | LOCK_QUICKSLOT_BAR
        | SET_PHYSICS_CONTROLLER
        | SET_LOOK_AT_ENABLED
        | SET_ATMOSPHERE
        | HIGHLIGHT_GUI_ELEMENT
        | FB_SET_EFFECT_ENABLED
        | SHOW_AREA_UNLOCKED_NOTIFICATION => 2,
        DISPLAY_PORTRAIT_MESSAGE
        | SET_WORLD_MAP_LOCATION_STATUS
        | GET_PLAYER_MAP_PATCH
        | GET_PLAYER_MAP_PIN
        | WORLD_MAP_START_TRAVELLING
        | BEGIN_TRAINING_STEP
        | FB_SET_EFFECT_RESOURCE => 3,
        SET_QUICKSLOT | SET_CHAMPIONSHIP_SCOREBOARD_ENTRY | SET_TOURNAMENT_SCOREBOARD_ENTRY => 4,
        SHOW_FLOATY_ICON => 2, // ShowFloatyIcon
        DISPLAY_FLOATY_MESSAGE | SHOW_POPUP => 5,
        ADD_GENERAL_SCOREBOARD_ENTRY => 6,
        _ => return None,
    })
}

/// `ScriptCommand::CREATEPOOL` (0x006598D0): the template resource and the size popped, the pool asked of the controlled
/// creature's area (`CCArea::CreatePool` 0x00687410), its answer pushed.
#[cfg(test)]
mod create_pool_tests {
    use std::sync::Arc;

    use crate::gui::GameMode;
    use crate::scripting::commands::CREATE_POOL;
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Float as F, Int as I};
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::pool::EMPTY_SLOT;
    use crate::world::state::object::ObjectType;

    /// CreatePool run by the hero with `args`: its result and what it leaves on the stack.
    fn run(w: &mut World, args: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: CREATE_POOL,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine
            .run(&script, &mut Functions::new(w))
            .map(|_| ())
            .map_err(|e| e.to_string());
        (ran, machine.stack().to_vec())
    }

    fn res(name: &str) -> Value {
        Value::Resource(name.into())
    }

    /// A top cell that is no resource fails the command (StackPopResource at 0x0065991D, -639 at 0x00659937): no pool.
    #[test]
    fn create_pool_0x006598d0_fails_on_a_template_that_is_no_resource() {
        let (mut w, area) = world();
        w.interface.game_mode = GameMode::Loading;
        let (ran, _) = run(&mut w, &[Value::String("wolf.utc".into()), I(3)]);
        assert!(ran.is_err());
        assert_eq!(w.pool(area, "wolf.utc"), None);
    }

    /// The resource comes first, the size under it; a size that is no int fails the command (JZ at 0x00659954): no pool.
    #[test]
    fn create_pool_0x006598d0_fails_on_a_size_that_is_no_int() {
        let (mut w, area) = world();
        w.interface.game_mode = GameMode::Loading;
        let (ran, _) = run(&mut w, &[res("wolf.utc"), F(3.0)]);
        assert!(ran.is_err());
        assert_eq!(w.pool(area, "wolf.utc"), None);
        let (ran, _) = run(&mut w, &[I(3), res("wolf.utc")]);
        assert!(ran.is_err(), "the resource is popped first");
        assert_eq!(w.pool(area, "wolf.utc"), None);
    }

    /// No controlled creature, or one whose area is no area (`GetControlledCreatureArea` 0x005D6B30 null, JZ at 0x00659965):
    /// CCArea::CreatePool is not called and FALSE is pushed, even in the loading mode.
    #[test]
    fn create_pool_0x006598d0_pushes_false_without_a_controlled_creatures_area() {
        let (mut w, area) = world();
        w.interface.game_mode = GameMode::Loading;
        let hero = w.hero();
        w.party_state.selection.clear();
        let (ran, stack) = run(&mut w, &[res("wolf.utc"), I(3)]);
        assert!(ran.is_ok());
        assert_eq!(stack, [I(0)]);
        assert_eq!(w.pool(area, "wolf.utc"), None);

        w.party_state.selection = vec![hero];
        let module = w.module();
        w.get_mut(hero).unwrap().area = module; // an object that is no area
        assert_ne!(w.get(module).map(|o| o.kind), Some(ObjectType::Area));
        let (ran, stack) = run(&mut w, &[res("wolf.utc"), I(3)]);
        assert!(ran.is_ok());
        assert_eq!(stack, [I(0)]);
        assert_eq!(w.pool(module, "wolf.utc"), None);
        assert_eq!(w.pool(area, "wolf.utc"), None);
    }

    /// With the controlled creature in an area the pool is opened there, `size` slots empty, and CreatePool's answer pushed:
    /// TRUE the first time, FALSE for a template already pooled (0x00687410), and nothing in another area.
    #[test]
    fn create_pool_0x006598d0_opens_the_pool_in_the_controlled_creatures_area() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), crate::math::Vec3::ZERO);
        w.interface.game_mode = GameMode::Loading;
        let (ran, stack) = run(&mut w, &[res("wolf.utc"), I(3)]);
        assert!(ran.is_ok());
        assert_eq!(stack, [I(1)]);
        assert_eq!(w.pool(area, "wolf.utc"), Some(&[EMPTY_SLOT; 3][..]));
        assert_eq!(w.pool(other, "wolf.utc"), None);
        let (_, stack) = run(&mut w, &[res("wolf.utc"), I(3)]);
        assert_eq!(stack, [I(0)], "that pool exists");
    }

    /// CreatePool's refusals come back as FALSE: outside the loading mode, and for a size outside 1 to 50 (0x00687410).
    #[test]
    fn create_pool_0x006598d0_pushes_create_pools_refusal() {
        let (mut w, area) = world();
        let (_, stack) = run(&mut w, &[res("wolf.utc"), I(3)]);
        assert_eq!(stack, [I(0)], "not the loading mode");
        w.interface.game_mode = GameMode::Loading;
        let (_, stack) = run(&mut w, &[res("wolf.utc"), I(51)]);
        assert_eq!(stack, [I(0)]);
        assert_eq!(w.pool(area, "wolf.utc"), None);
    }
}

/// The atmosphere commands (`ScriptCommand::SETATMOSPHERE` 0x00664A10, `SETATMOSPHERE_RGB` 0x00664D60, `RESETATMOSPHERE`
/// 0x00664E80): the controlled creature's area is looked up before anything else.
#[cfg(test)]
mod atmosphere_tests {
    use crate::scripting::commands::{RESET_ATMOSPHERE, SET_ATMOSPHERE, SET_ATMOSPHERE_RGB};
    use std::sync::Arc;

    use crate::scripting::value::Value::{Float as F, Int as I};
    use crate::test_support::world;
    use crate::{
        scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
            value::Value,
        },
        world::World,
    };

    /// A script command run by the hero, its result kept.
    fn run(w: &mut World, command: u16, args: &[Value]) -> Result<(), String> {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string())
    }

    /// With no controlled area the handlers return 0 before the id is examined (JZ at 0x00664A59, 0x00664DD1); with one, an id
    /// with no slot fails the script (-640).
    #[test]
    fn set_atmosphere_0x00664a10_tests_the_area_before_the_parameter() {
        let (mut w, _area) = world();
        w.party_state.selection.clear(); // nobody controlled: no area
        assert!(
            run(&mut w, SET_ATMOSPHERE, &[I(8), F(1.0)]).is_ok(),
            "no area: a bad id returns"
        );
        assert!(
            run(&mut w, SET_ATMOSPHERE_RGB, &[I(5), F(1.0), F(1.0), F(1.0)]).is_ok(),
            "no area: a bad id returns"
        );
        assert!(w.interface.atmosphere.is_empty());
        let hero = w.hero();
        w.party_state.selection = vec![hero];
        assert!(run(&mut w, SET_ATMOSPHERE, &[I(8), F(1.0)]).is_err());
        assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[I(5), F(1.0), F(1.0), F(1.0)]).is_err());
        assert!(run(&mut w, SET_ATMOSPHERE, &[I(3), F(1.0)]).is_ok());
        assert_eq!(w.interface.atmosphere.len(), 1);
    }

    /// ResetAtmosphere does nothing without a controlled area (JZ at 0x00664E94), and clears the sets with one.
    #[test]
    fn reset_atmosphere_0x00664e80_needs_an_area() {
        let (mut w, _area) = world();
        let hero = w.hero();
        run(&mut w, SET_ATMOSPHERE, &[I(3), F(1.0)]).unwrap();
        w.party_state.selection.clear(); // nobody controlled: no area
        run(&mut w, RESET_ATMOSPHERE, &[]).unwrap();
        assert_eq!(w.interface.atmosphere.len(), 1, "kept: no area, nothing reset");
        w.party_state.selection = vec![hero];
        run(&mut w, RESET_ATMOSPHERE, &[]).unwrap();
        assert!(w.interface.atmosphere.is_empty());
    }

    /// The ids SETATMOSPHERE's jump table (0x00664A77, table 0x00664CE4) sends to its default, -640 (0x00664CD6).
    const NO_FLOAT: [i32; 5] = [8, 19, 20, 21, 23];

    /// 0x00664A10: with a controlled area, every id from 0 to 29 the table gives a case stores the float under that id
    /// (each case's FSTP, then `XOR EAX, EAX`), and the command succeeds.
    #[test]
    fn set_atmosphere_0x00664a10_sets_each_float_parameter() {
        let (mut w, _area) = world();
        for id in (0..=29).filter(|id| !NO_FLOAT.contains(id)) {
            let value = id as f32 + 0.25;
            assert!(run(&mut w, SET_ATMOSPHERE, &[I(id), F(value)]).is_ok(), "id {id}");
            let stored = w.interface.atmosphere.iter().find(|(p, _)| *p == id).map(|e| e.1[0]);
            assert_eq!(stored, Some(value), "id {id}");
        }
        assert_eq!(w.interface.atmosphere.len(), 25);
    }

    /// 0x00664A10: a second set of one id writes the same slot again, so the last value is the one kept.
    #[test]
    fn set_atmosphere_0x00664a10_a_second_set_replaces_the_first() {
        let (mut w, _area) = world();
        run(&mut w, SET_ATMOSPHERE, &[I(29), F(1.0)]).unwrap();
        run(&mut w, SET_ATMOSPHERE, &[I(29), F(2.5)]).unwrap();
        let entries: Vec<_> = w.interface.atmosphere.iter().filter(|(p, _)| *p == 29).collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].1[0], 2.5);
    }

    /// 0x00664A10: the colour ids, any id above 29 and a negative id (`CMP ECX, 0x1D; JA` at 0x00664A71, unsigned) fail the
    /// command with -640 and set nothing.
    #[test]
    fn set_atmosphere_0x00664a10_an_id_with_no_float_fails_and_sets_nothing() {
        let (mut w, _area) = world();
        for id in NO_FLOAT.into_iter().chain([30, 31, 1000, -1, i32::MIN]) {
            assert!(run(&mut w, SET_ATMOSPHERE, &[I(id), F(1.0)]).is_err(), "id {id}");
        }
        assert!(w.interface.atmosphere.is_empty());
    }

    /// 0x00664A10: with no controlled area (`JZ` at 0x00664A59) a good id is not set either, and the command succeeds.
    #[test]
    fn set_atmosphere_0x00664a10_no_area_sets_nothing() {
        let (mut w, _area) = world();
        w.party_state.selection.clear();
        for id in [0, 3, 29, 8, 30, -1] {
            assert!(run(&mut w, SET_ATMOSPHERE, &[I(id), F(1.0)]).is_ok(), "id {id}");
        }
        assert!(w.interface.atmosphere.is_empty());
    }

    /// 0x00664A10: a first cell that is no int (`JNZ` at 0x00664A25 not taken) or a second that is no float (`JZ` at
    /// 0x00664A43) fails the command with -639 (0x00664A27), and nothing is set.
    #[test]
    fn set_atmosphere_0x00664a10_a_bad_cell_fails_the_command() {
        let (mut w, _area) = world();
        assert!(run(&mut w, SET_ATMOSPHERE, &[F(3.0), F(1.0)]).is_err(), "no int first");
        assert!(run(&mut w, SET_ATMOSPHERE, &[I(3), I(1)]).is_err(), "no float second");
        assert!(run(&mut w, SET_ATMOSPHERE, &[I(3), Value::String("x".into())]).is_err());
        assert!(w.interface.atmosphere.is_empty());
    }

    /// 0x00664A10 stores the popped float as it is (FLD, FSTP of a float): no clamp, a negative, a large value and zero kept.
    #[test]
    fn set_atmosphere_0x00664a10_stores_the_float_unchecked() {
        let (mut w, _area) = world();
        for value in [-7.5, 0.0, 12345.0, 1.0e-3] {
            run(&mut w, SET_ATMOSPHERE, &[I(5), F(value)]).unwrap();
            let stored = w.interface.atmosphere.iter().find(|(p, _)| *p == 5).map(|e| e.1[0]);
            assert_eq!(stored, Some(value));
        }
    }

    /// 0x00664A10 pushes nothing (no StackPush call): a cell under the call is all that is left.
    #[test]
    fn set_atmosphere_0x00664a10_pushes_nothing() {
        let (mut w, _area) = world();
        let hero = w.hero();
        let stack = crate::test_support::call_counted(&mut w, hero, SET_ATMOSPHERE, &[I(3), F(1.0), I(77)], 2);
        assert_eq!(stack, [I(77)]);
    }

    use super::{CLOUD_COLOUR, CLOUD_COLOUR_FLOATS, FOG_COLOUR, SUN_COLOUR, SUN_COLOUR_FLOATS};

    /// The stored value of a sky entry, by its id.
    fn sky(w: &World, id: i32) -> Option<[f32; 3]> {
        w.interface.atmosphere.iter().find(|(p, _)| *p == id).map(|e| e.1)
    }

    fn rgb(w: &mut World, id: i32, [r, g, b]: [f32; 3]) -> Result<(), String> {
        run(w, SET_ATMOSPHERE_RGB, &[I(id), F(r), F(g), F(b)])
    }

    /// SETATMOSPHERE_RGB 0x00664D60, id 20 (0x00664E4C): the three floats go to block +0x28, +0x2C and +0x30, SetAtmosphere's
    /// ids 0, 1 and 2, in the order popped.
    #[test]
    fn set_atmosphere_rgb_0x00664d60_sun_writes_the_floats_of_ids_0_to_2() {
        let (mut w, _area) = world();
        assert!(rgb(&mut w, SUN_COLOUR, [0.1, 0.2, 0.3]).is_ok());
        assert_eq!(SUN_COLOUR_FLOATS, [0, 1, 2]);
        assert_eq!(sky(&w, 0), Some([0.1, 0.0, 0.0]));
        assert_eq!(sky(&w, 1), Some([0.2, 0.0, 0.0]));
        assert_eq!(sky(&w, 2), Some([0.3, 0.0, 0.0]));
        assert_eq!(w.interface.atmosphere.len(), 3);
    }

    /// 0x00664D60, id 21 (0x00664E25): the floats go to block +0x68, +0x6C and +0x70, SetAtmosphere's ids 11, 12 and 13.
    #[test]
    fn set_atmosphere_rgb_0x00664d60_clouds_write_the_floats_of_ids_11_to_13() {
        let (mut w, _area) = world();
        assert!(rgb(&mut w, CLOUD_COLOUR, [0.4, 0.5, 0.6]).is_ok());
        assert_eq!(CLOUD_COLOUR_FLOATS, [11, 12, 13]);
        assert_eq!(sky(&w, 11), Some([0.4, 0.0, 0.0]));
        assert_eq!(sky(&w, 12), Some([0.5, 0.0, 0.0]));
        assert_eq!(sky(&w, 13), Some([0.6, 0.0, 0.0]));
        assert_eq!(w.interface.atmosphere.len(), 3);
    }

    /// 0x00664D60 and 0x00664A10 write the same floats: the later write of either command is the value kept.
    #[test]
    fn set_atmosphere_rgb_0x00664d60_shares_its_floats_with_set_atmosphere() {
        let (mut w, _area) = world();
        rgb(&mut w, SUN_COLOUR, [0.1, 0.2, 0.3]).unwrap();
        run(&mut w, SET_ATMOSPHERE, &[I(1), F(0.9)]).unwrap();
        assert_eq!(
            sky(&w, 1),
            Some([0.9, 0.0, 0.0]),
            "SetAtmosphere after the colour changes its green"
        );
        run(&mut w, SET_ATMOSPHERE, &[I(12), F(0.7)]).unwrap();
        rgb(&mut w, CLOUD_COLOUR, [0.4, 0.5, 0.6]).unwrap();
        assert_eq!(
            sky(&w, 12),
            Some([0.5, 0.0, 0.0]),
            "the colour after SetAtmosphere replaces it"
        );
        assert_eq!(w.interface.atmosphere.len(), 6);
    }

    /// 0x00664D60, id 23 (0x00664DFF): block +0x00..+0x08, no SetAtmosphere id's: one entry of the three floats, a later set
    /// replacing it; a SetAtmosphere write leaves it alone.
    #[test]
    fn set_atmosphere_rgb_0x00664d60_fog_is_its_own_three_floats() {
        let (mut w, _area) = world();
        assert!(rgb(&mut w, FOG_COLOUR, [0.1, 0.2, 0.3]).is_ok());
        assert_eq!(sky(&w, FOG_COLOUR), Some([0.1, 0.2, 0.3]));
        rgb(&mut w, FOG_COLOUR, [0.7, 0.8, 0.9]).unwrap();
        assert_eq!(sky(&w, FOG_COLOUR), Some([0.7, 0.8, 0.9]));
        run(&mut w, SET_ATMOSPHERE, &[I(0), F(5.0)]).unwrap();
        assert_eq!(sky(&w, FOG_COLOUR), Some([0.7, 0.8, 0.9]));
        assert_eq!(w.interface.atmosphere.len(), 2);
    }

    /// 0x00664D60: with an area, any id but 20, 21 and 23 returns -640 (0x00664DF4) and sets nothing.
    #[test]
    fn set_atmosphere_rgb_0x00664d60_any_other_id_fails_and_sets_nothing() {
        let (mut w, _area) = world();
        for id in [22, 19, 24, 0, 1, 11, -1, i32::MIN] {
            assert!(rgb(&mut w, id, [1.0, 1.0, 1.0]).is_err(), "id {id}");
        }
        assert!(w.interface.atmosphere.is_empty());
    }

    /// 0x00664D60: with no controlled area (`JZ` at 0x00664DD1) any id, a good one included, returns 0 and sets nothing.
    #[test]
    fn set_atmosphere_rgb_0x00664d60_no_area_sets_nothing() {
        let (mut w, _area) = world();
        w.party_state.selection.clear();
        for id in [SUN_COLOUR, CLOUD_COLOUR, FOG_COLOUR, 22, -1] {
            assert!(rgb(&mut w, id, [1.0, 1.0, 1.0]).is_ok(), "id {id}");
        }
        assert!(w.interface.atmosphere.is_empty());
    }

    /// 0x00664D60: a first cell that is no int, or any of the three after it that is no float, fails with -639 (0x00664D76).
    #[test]
    fn set_atmosphere_rgb_0x00664d60_a_bad_cell_fails_the_command() {
        let (mut w, _area) = world();
        assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[F(20.0), F(1.0), F(1.0), F(1.0)]).is_err());
        assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[I(SUN_COLOUR), I(1), F(1.0), F(1.0)]).is_err());
        assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[I(SUN_COLOUR), F(1.0), I(1), F(1.0)]).is_err());
        assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[I(FOG_COLOUR), F(1.0), F(1.0), I(1)]).is_err());
        assert!(w.interface.atmosphere.is_empty());
    }

    /// 0x00664D60 stores each float as popped (FLD, FSTP at 0x00664DFF..0x00664E5E), with no clamp: values below 0 and above
    /// 1 are kept, for the shared floats as for the fog's.
    #[test]
    fn set_atmosphere_rgb_0x00664d60_stores_the_floats_unclamped() {
        let (mut w, _area) = world();
        rgb(&mut w, SUN_COLOUR, [-1.5, 255.0, 1.0e9]).unwrap();
        assert_eq!(sky(&w, 0), Some([-1.5, 0.0, 0.0]));
        assert_eq!(sky(&w, 1), Some([255.0, 0.0, 0.0]));
        assert_eq!(sky(&w, 2), Some([1.0e9, 0.0, 0.0]));
        rgb(&mut w, FOG_COLOUR, [-0.25, 2.0, -300.0]).unwrap();
        assert_eq!(sky(&w, FOG_COLOUR), Some([-0.25, 2.0, -300.0]));
    }

    /// 0x00664D60 pops its four cells (0x00664D6D..0x00664DB4) and pushes nothing: the cell under the call is left.
    #[test]
    fn set_atmosphere_rgb_0x00664d60_stores_unclamped_and_pushes_nothing() {
        let (mut w, _area) = world();
        let hero = w.hero();
        let cells = [I(FOG_COLOUR), F(-2.0), F(300.0), F(0.0), I(77)];
        let stack = crate::test_support::call_counted(&mut w, hero, SET_ATMOSPHERE_RGB, &cells, 4);
        assert_eq!(stack, [I(77)]);
        assert_eq!(sky(&w, FOG_COLOUR), Some([-2.0, 300.0, 0.0]));
    }

    /// RESETATMOSPHERE 0x00664E80: the live block copied back from the area's own (0x005CFB70): every float SetAtmosphere set
    /// and every colour SetAtmosphereRGB set, the fog's included, is undone.
    #[test]
    fn reset_atmosphere_0x00664e80_undoes_floats_and_colours() {
        let (mut w, _area) = world();
        run(&mut w, SET_ATMOSPHERE, &[I(5), F(1.0)]).unwrap();
        run(&mut w, SET_ATMOSPHERE, &[I(29), F(2.0)]).unwrap();
        rgb(&mut w, SUN_COLOUR, [0.1, 0.2, 0.3]).unwrap();
        rgb(&mut w, CLOUD_COLOUR, [0.4, 0.5, 0.6]).unwrap();
        rgb(&mut w, FOG_COLOUR, [0.7, 0.8, 0.9]).unwrap();
        assert!(run(&mut w, RESET_ATMOSPHERE, &[]).is_ok());
        assert!(w.interface.atmosphere.is_empty(), "{:?}", w.interface.atmosphere);
    }

    /// 0x00664E80: after a reset the set commands write over the restored block again, each set taken afresh.
    #[test]
    fn reset_atmosphere_0x00664e80_later_sets_take_again() {
        let (mut w, _area) = world();
        run(&mut w, SET_ATMOSPHERE, &[I(3), F(1.0)]).unwrap();
        run(&mut w, RESET_ATMOSPHERE, &[]).unwrap();
        run(&mut w, SET_ATMOSPHERE, &[I(4), F(2.0)]).unwrap();
        rgb(&mut w, FOG_COLOUR, [0.1, 0.2, 0.3]).unwrap();
        assert_eq!(sky(&w, 3), None, "the reset value is not brought back");
        assert_eq!(sky(&w, 4), Some([2.0, 0.0, 0.0]));
        assert_eq!(sky(&w, FOG_COLOUR), Some([0.1, 0.2, 0.3]));
        assert_eq!(w.interface.atmosphere.len(), 2);
    }

    /// 0x00664E80 pops nothing and pushes nothing, and answers 0 (`XOR EAX, EAX` at 0x00664EA1) with or without an area and
    /// with nothing set: the cells under the call are left as they were.
    #[test]
    fn reset_atmosphere_0x00664e80_takes_and_leaves_the_stack_alone() {
        let (mut w, _area) = world();
        let hero = w.hero();
        let under = [I(5), F(1.5)];
        let stack = crate::test_support::call_counted(&mut w, hero, RESET_ATMOSPHERE, &under, 0);
        assert_eq!(stack.len(), 2);
        assert!(stack.contains(&I(5)) && stack.contains(&F(1.5)));
        assert!(w.interface.atmosphere.is_empty());
        w.party_state.selection.clear();
        assert!(run(&mut w, RESET_ATMOSPHERE, &[]).is_ok(), "no area: still 0");
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::GUI_HIGHLIGHTS;
    use crate::scripting::commands::{BEGIN_TRAINING_STEP, HIGHLIGHT_GUI_ELEMENT, SET_TRAINING_MODE};
    use crate::scripting::commands::{LINK_AREA_MINI_MAPS, SET_CHEAT_USED_FLAG, SET_ZOOM_LEVEL};
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;

    /// Fixture: every slot highlighted, slot n with the argument n + 1.
    fn highlight_every_slot(w: &mut crate::world::World, hero: u32) {
        for slot in 0..GUI_HIGHLIGHTS {
            let index = i32::try_from(slot).expect("a small index");
            crate::test_support::call(w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(index), I(index + 1)]);
        }
        assert!(w.interface.gui_highlights.iter().all(Option::is_some));
    }

    fn link(w: &mut crate::world::World, a: &str, b: &str) -> Vec<Value> {
        let args = [Value::String(a.into()), Value::String(b.into())];
        crate::test_support::call(w, 0, LINK_AREA_MINI_MAPS, &args)
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.to_owned(), b.to_owned())
    }

    /// Runs SetTournamentScoreboardEntry with `cells` as its four arguments (the first on top, as the compiler pushes them):
    /// whether the command succeeded and the stack left.
    fn set_tournament(w: &mut crate::world::World, cells: &[Value]) -> (bool, Vec<Value>) {
        use crate::scripting::commands::SET_TOURNAMENT_SCOREBOARD_ENTRY;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_TOURNAMENT_SCOREBOARD_ENTRY,
            args: 4,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let ran = machine.run(&script, &mut Functions::new(w)).is_ok();
        (ran, machine.stack().to_vec())
    }

    fn entry(name: &str, flag: bool, is_player: bool) -> crate::gui::BracketEntry {
        crate::gui::BracketEntry {
            name: name.to_owned(),
            flag,
            is_player,
        }
    }

    fn st(text: &str) -> Value {
        Value::String(text.into())
    }

    fn all_empty(w: &crate::world::World) -> bool {
        w.interface
            .tournament_scoreboard
            .iter()
            .all(|e| *e == crate::gui::BracketEntry::default())
    }

    /// `ScriptCommand::SETTOURNAMENTSCOREBOARDENTRY` 0x006634B0 pops the id (0x006634F1), the name (0x00663516), then the
    /// defeated flag (0x00663549) and the is-player flag (0x00663565), handed in that order to
    /// `ForScript_SetTournamentScoreboardEntry` (0x0072B690); it answers nothing.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_pops_id_name_flag_then_is_player() {
        let mut w = crate::world::World::default();
        let (ran, stack) = set_tournament(&mut w, &[I(3), st("Knight"), I(1), I(0)]);
        assert!(ran);
        assert!(stack.is_empty());
        assert_eq!(w.interface.tournament_scoreboard[3], entry("Knight", true, false));
        let (ran, _) = set_tournament(&mut w, &[I(4), st("Hero"), I(0), I(1)]);
        assert!(ran);
        assert_eq!(w.interface.tournament_scoreboard[4], entry("Hero", false, true));
    }

    /// Both flags are any non-zero (`SETNZ` at 0x00663590 and 0x00663598): a negative or large int is true, 0 alone false.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_flags_are_any_non_zero() {
        let mut w = crate::world::World::default();
        for (value, set) in [(0, false), (1, true), (-1, true), (7, true), (i32::MIN, true)] {
            let (ran, _) = set_tournament(&mut w, &[I(0), st("a"), I(value), I(value)]);
            assert!(ran);
            assert_eq!(
                w.interface.tournament_scoreboard[0],
                entry("a", set, set),
                "flags of {value}"
            );
        }
    }

    /// The id is bounded unsigned against 15 (`CMP EDI,0xF / JNC` at 0x0072B695): 0 and 14 are slots; 15, a larger id and a
    /// negative one write nothing, and the command still succeeds.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_ids_0_to_14_alone_are_slots() {
        use crate::gui::TOURNAMENT_SLOTS;
        let last = i32::try_from(TOURNAMENT_SLOTS).expect("a small count") - 1;
        let mut w = crate::world::World::default();
        for id in [last + 1, 1000, -1, i32::MIN] {
            let (ran, stack) = set_tournament(&mut w, &[I(id), st("out"), I(1), I(1)]);
            assert!(ran, "an id of {id} does not fail the command");
            assert!(stack.is_empty());
            assert!(all_empty(&w), "an id of {id} writes nothing");
        }
        assert_eq!(w.interface.tournament_scoreboard.len(), TOURNAMENT_SLOTS);
        set_tournament(&mut w, &[I(0), st("first"), I(0), I(0)]);
        set_tournament(&mut w, &[I(last), st("last"), I(1), I(0)]);
        assert_eq!(w.interface.tournament_scoreboard[0], entry("first", false, false));
        assert_eq!(
            w.interface.tournament_scoreboard[TOURNAMENT_SLOTS - 1],
            entry("last", true, false)
        );
    }

    /// An id cell that is no int fails the command (-639: `JZ` at 0x006634F8 to 0x0066352C) before anything is written.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_an_id_that_is_no_int_fails() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_tournament(&mut w, &[st("2"), st("a"), I(1), I(1)]);
        assert!(!ran);
        assert!(all_empty(&w));
    }

    /// A name cell that is no string fails the command (-639: `JNZ` at 0x0066351D not taken), the slot unwritten.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_a_name_that_is_no_string_fails() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_tournament(&mut w, &[I(2), I(5), I(1), I(1)]);
        assert!(!ran);
        assert!(all_empty(&w));
    }

    /// A flag cell that is no int, either of them, fails the command (-639: `JZ` at 0x00663550 and 0x0066356C), the slot
    /// unwritten.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_a_flag_that_is_no_int_fails() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_tournament(&mut w, &[I(2), st("a"), st("x"), I(1)]);
        assert!(!ran);
        assert!(all_empty(&w));
        let (ran, _) = set_tournament(&mut w, &[I(2), st("a"), I(1), st("x")]);
        assert!(!ran);
        assert!(all_empty(&w));
    }

    /// A second set of a slot replaces its name, flag and is-player (the writes to the entry's +0x58, +0x80 and +0x90 in
    /// 0x0072B690); the championship bracket is left alone.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_a_second_set_replaces_the_slot() {
        let mut w = crate::world::World::default();
        let championship = w.interface.championship_scoreboard.clone();
        set_tournament(&mut w, &[I(5), st("first"), I(1), I(1)]);
        set_tournament(&mut w, &[I(5), st("second"), I(0), I(0)]);
        assert_eq!(w.interface.tournament_scoreboard[5], entry("second", false, false));
        let set = w
            .interface
            .tournament_scoreboard
            .iter()
            .filter(|e| **e != crate::gui::BracketEntry::default())
            .count();
        assert_eq!(set, 1);
        assert_eq!(w.interface.championship_scoreboard, championship);
    }

    /// `ScriptCommand::GETGRAPHICSDETAILLEVEL` 0x00654CE0 pushes the ClientOptions attribute at +0x4F0 (read at 0x00654CEC,
    /// pushed by StackPushInteger at 0x00654CF8) as the script's integer: whatever level the host set.
    #[test]
    fn get_graphics_detail_level_0x00654ce0_pushes_the_options_level() {
        use crate::scripting::commands::GET_GRAPHICS_DETAIL_LEVEL;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        for level in [0, 1, 2, 4] {
            w.interface.graphics_detail_level = level;
            assert_eq!(
                crate::test_support::call(&mut w, hero, GET_GRAPHICS_DETAIL_LEVEL, &[]),
                [I(level)]
            );
        }
    }

    /// `ScriptCommand::GETGRAPHICSDETAILLEVEL` 0x00654CE0 pops nothing (no StackPop call in 0x00654CE0..0x00654D0B): a
    /// cell under the call stays beneath the pushed level, and the command's arity is 0.
    #[test]
    fn get_graphics_detail_level_0x00654ce0_takes_no_argument() {
        use crate::scripting::commands::GET_GRAPHICS_DETAIL_LEVEL;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.interface.graphics_detail_level = 1;
        let stack = crate::test_support::call_counted(&mut w, hero, GET_GRAPHICS_DETAIL_LEVEL, &[I(7)], 0);
        assert_eq!(stack, [I(7), I(1)]);
        assert_eq!(super::arity(GET_GRAPHICS_DETAIL_LEVEL), Some(0));
    }

    /// `ScriptCommand::GETGRAPHICSDETAILLEVEL` 0x00654CE0 answers 3, the game's highest level, until the host sets the
    /// option.
    #[test]
    fn get_graphics_detail_level_0x00654ce0_answers_3_until_the_host_sets_it() {
        use crate::scripting::commands::GET_GRAPHICS_DETAIL_LEVEL;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert_eq!(
            crate::test_support::call(&mut w, hero, GET_GRAPHICS_DETAIL_LEVEL, &[]),
            [I(3)]
        );
    }

    /// `ScriptCommand::SHOWGENERALSCOREBOARDGUI` 0x00663030 reads nothing from the script's stack (no StackPop call in
    /// 0x00663030..0x006630C2): a cell under the call is still there after it, and the command's arity is 0.
    #[test]
    fn show_general_scoreboard_gui_0x00663030_takes_no_argument() {
        use crate::scripting::commands::SHOW_GENERAL_SCOREBOARD_GUI;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let under = [I(5), Value::String("kept".into())];
        let stack = crate::test_support::call_counted(&mut w, hero, SHOW_GENERAL_SCOREBOARD_GUI, &under, 0);
        assert_eq!(stack.len(), 2, "both cells under the call are left");
        assert!(stack.contains(&I(5)));
        assert!(stack.contains(&Value::String("kept".into())));
        assert_eq!(super::arity(SHOW_GENERAL_SCOREBOARD_GUI), Some(0));
    }

    /// `ScriptCommand::SHOWGENERALSCOREBOARDGUI` 0x00663030 answers 0 on its only path (`XOR EAX, EAX` at 0x006630B1), with
    /// no condition before it: the script runs on to what follows, each time it is called.
    #[test]
    fn show_general_scoreboard_gui_0x00663030_always_succeeds_and_the_script_goes_on() {
        use crate::scripting::commands::SHOW_GENERAL_SCOREBOARD_GUI;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let (mut w, _) = crate::test_support::world();
        let show = || Op::Action {
            command: SHOW_GENERAL_SCOREBOARD_GUI,
            args: 0,
        };
        let ops = vec![show(), show(), Op::Const(I(9)), Op::Retn];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(&mut w));
        assert!(ran.is_ok(), "the command does not fail");
        assert_eq!(
            machine.stack().to_vec(),
            [I(9)],
            "the instruction after the two calls ran"
        );
    }

    /// `ScriptCommand::SHOWGENERALSCOREBOARDGUI` 0x00663030 is void: it pushes nothing for the script (no StackPush call
    /// in the function).
    #[test]
    fn show_general_scoreboard_gui_0x00663030_pushes_no_result() {
        use crate::scripting::commands::SHOW_GENERAL_SCOREBOARD_GUI;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let stack = crate::test_support::call(&mut w, hero, SHOW_GENERAL_SCOREBOARD_GUI, &[]);
        assert!(stack.is_empty(), "{stack:?}");
    }

    /// `ScriptCommand::SHOWCHAMPIONSHIPSCOREBOARDGUI` 0x006630D0 reads nothing from the script's stack (no StackPop call
    /// in 0x006630D0..0x00663162): the cells under the call are still there after it, and the command's arity is 0.
    #[test]
    fn show_championship_scoreboard_gui_0x006630d0_takes_no_argument() {
        use crate::scripting::commands::SHOW_CHAMPIONSHIP_SCOREBOARD_GUI;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let under = [I(5), Value::String("kept".into())];
        let stack = crate::test_support::call_counted(&mut w, hero, SHOW_CHAMPIONSHIP_SCOREBOARD_GUI, &under, 0);
        assert_eq!(stack.len(), 2, "both cells under the call are left");
        assert!(stack.contains(&I(5)));
        assert!(stack.contains(&Value::String("kept".into())));
        assert_eq!(super::arity(SHOW_CHAMPIONSHIP_SCOREBOARD_GUI), Some(0));
    }

    /// `ScriptCommand::SHOWCHAMPIONSHIPSCOREBOARDGUI` 0x006630D0 answers 0 on its only path (`XOR EAX, EAX` at
    /// 0x00663151), pushing nothing: the script runs on to what follows, each time it is called.
    #[test]
    fn show_championship_scoreboard_gui_0x006630d0_returns_zero_and_the_script_goes_on() {
        use crate::scripting::commands::SHOW_CHAMPIONSHIP_SCOREBOARD_GUI;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let (mut w, _) = crate::test_support::world();
        let show = || Op::Action {
            command: SHOW_CHAMPIONSHIP_SCOREBOARD_GUI,
            args: 0,
        };
        let ops = vec![show(), show(), Op::Const(I(9)), Op::Retn];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(&mut w));
        assert!(ran.is_ok(), "the command does not fail");
        assert_eq!(
            machine.stack().to_vec(),
            [I(9)],
            "only the instruction after the two calls left a value"
        );
    }

    /// `ScriptCommand::SHOWCHAMPIONSHIPSCOREBOARDGUI` 0x006630D0 asks for the full-screen scene "ChampionshipScoreboard"
    /// (the name at 0xB07F7C, sent at 0x0066312A); the install has no movie for it (dev/GUI_SCENES.md row 0x19), so the
    /// request is the log's line for the championship scoreboard, once per call, and nothing else.
    #[test]
    fn show_championship_scoreboard_gui_0x006630d0_requests_the_championship_scoreboard() {
        use crate::scripting::commands::SHOW_CHAMPIONSHIP_SCOREBOARD_GUI;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let (mut w, _) = crate::test_support::world();
        let ops = vec![
            Op::Action {
                command: SHOW_CHAMPIONSHIP_SCOREBOARD_GUI,
                args: 0,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut functions = Functions::new(&mut w);
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(functions.log, ["gui: championship scoreboard"]);
    }

    /// `ScriptCommand::SHOWTOURNAMENTSCOREBOARDGUI` 0x00663170 reads nothing from the script's stack (no StackPop call
    /// in 0x00663170..0x00663202): the cells under the call are still there after it, and the command's arity is 0.
    #[test]
    fn show_tournament_scoreboard_gui_0x00663170_takes_no_argument() {
        use crate::scripting::commands::SHOW_TOURNAMENT_SCOREBOARD_GUI;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let under = [I(5), Value::String("kept".into())];
        let stack = crate::test_support::call_counted(&mut w, hero, SHOW_TOURNAMENT_SCOREBOARD_GUI, &under, 0);
        assert_eq!(stack.len(), 2, "both cells under the call are left");
        assert!(stack.contains(&I(5)));
        assert!(stack.contains(&Value::String("kept".into())));
        assert_eq!(super::arity(SHOW_TOURNAMENT_SCOREBOARD_GUI), Some(0));
    }

    /// `ScriptCommand::SHOWTOURNAMENTSCOREBOARDGUI` 0x00663170 answers 0 on its only path (`XOR EAX, EAX` at
    /// 0x006631F1), pushing nothing: the script runs on to what follows, each time it is called.
    #[test]
    fn show_tournament_scoreboard_gui_0x00663170_returns_zero_and_the_script_goes_on() {
        use crate::scripting::commands::SHOW_TOURNAMENT_SCOREBOARD_GUI;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let (mut w, _) = crate::test_support::world();
        let show = || Op::Action {
            command: SHOW_TOURNAMENT_SCOREBOARD_GUI,
            args: 0,
        };
        let ops = vec![show(), show(), Op::Const(I(9)), Op::Retn];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(&mut w));
        assert!(ran.is_ok(), "the command does not fail");
        assert_eq!(
            machine.stack().to_vec(),
            [I(9)],
            "only the instruction after the two calls left a value"
        );
    }

    /// `ScriptCommand::SHOWTOURNAMENTSCOREBOARDGUI` 0x00663170 asks for the full-screen scene "TournamentScoreboard"
    /// (the name at 0xB07FAC, sent at 0x006631CA); the install has no movie for it (dev/GUI_SCENES.md row 0x1A), so the
    /// request is the log's line for the tournament scoreboard, once per call, and nothing else.
    #[test]
    fn show_tournament_scoreboard_gui_0x00663170_requests_the_tournament_scoreboard() {
        use crate::scripting::commands::SHOW_TOURNAMENT_SCOREBOARD_GUI;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let (mut w, _) = crate::test_support::world();
        let ops = vec![
            Op::Action {
                command: SHOW_TOURNAMENT_SCOREBOARD_GUI,
                args: 0,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut functions = Functions::new(&mut w);
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(functions.log, ["gui: tournament scoreboard"]);
    }

    /// Runs `ops` then ShowPartyPickerGUI then `Retn` in `w`: whether the run succeeded, the stack left and the log.
    fn show_party_picker_gui(
        w: &mut crate::world::World,
        ops: Vec<crate::scripting::machine::Op>,
    ) -> (bool, Vec<Value>, Vec<String>) {
        use crate::scripting::commands::SHOW_PARTY_PICKER_GUI;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops = ops;
        ops.push(Op::Action {
            command: SHOW_PARTY_PICKER_GUI,
            args: 0,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(w);
        let ran = machine.run(&script, &mut functions).is_ok();
        let log = std::mem::take(&mut functions.log);
        (ran, machine.stack().to_vec(), log)
    }

    /// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0 reads nothing from the script's stack (`RET 0x8` at 0x0066365A, no
    /// StackPop call): the cells under the call stay, and the command's arity is 0.
    #[test]
    fn show_party_picker_gui_0x006635e0_takes_no_argument() {
        use crate::scripting::commands::SHOW_PARTY_PICKER_GUI;
        use crate::scripting::machine::Op;
        let mut w = crate::world::World::default();
        let under = vec![Op::Const(I(5)), Op::Const(Value::String("kept".into()))];
        let (ran, stack, _) = show_party_picker_gui(&mut w, under);
        assert!(ran, "the command does not fail");
        assert_eq!(stack, [I(5), Value::String("kept".into())]);
        assert_eq!(super::arity(SHOW_PARTY_PICKER_GUI), Some(0));
    }

    /// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0 answers 0 on its only path (`XOR EAX, EAX` at 0x00663649) and pushes
    /// nothing: the script runs on to what follows.
    #[test]
    fn show_party_picker_gui_0x006635e0_returns_zero_and_the_script_goes_on() {
        use crate::scripting::commands::SHOW_PARTY_PICKER_GUI;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut w = crate::world::World::default();
        let show = || Op::Action {
            command: SHOW_PARTY_PICKER_GUI,
            args: 0,
        };
        let ops = vec![show(), Op::Const(I(9)), Op::Retn];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let ran = machine.run(&script, &mut Functions::new(&mut w));
        assert!(ran.is_ok(), "the command does not fail");
        assert_eq!(
            machine.stack().to_vec(),
            [I(9)],
            "only the instruction after the call left a value"
        );
    }

    /// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0: ShowPartyPickerMessage's handler (0x007183A0) calls
    /// `SetGameMode(0xC, 0, 0)` (CALL 0x006414A0 at 0x007183B1): one request for the party picker on the controller's stack,
    /// unforced and with no cutscene or conversation data.
    #[test]
    fn show_party_picker_gui_0x006635e0_files_the_party_picker_unforced() {
        use super::GameMode;
        let mut w = crate::world::World::default();
        let (ran, _, log) = show_party_picker_gui(&mut w, Vec::new());
        assert!(ran, "the command does not fail");
        assert_eq!(w.interface.mode_requests.len(), 1);
        let request = w.interface.mode_requests.front().unwrap();
        assert_eq!((request.mode, request.force), (GameMode::PartyPicker, false));
        assert!(request.cutscene.is_none() && request.conversation.is_none());
        assert!(
            !w.interface.base_pending,
            "the picker is no base mode: the base slot is untouched"
        );
        assert_eq!(log, ["gui: party picker"]);
    }

    /// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0 tests nothing: the message always goes to the mode at index 0
    /// (0x00663612..0x00663620) and 0x007183A0 has no branch, so the request is filed with the picker's GUI status at 0 (or
    /// any value) and from combat as from explore.
    #[test]
    fn show_party_picker_gui_0x006635e0_asks_whatever_the_status_or_mode() {
        use super::GameMode;
        for (status, mode) in [(0, GameMode::Explore), (1, GameMode::Explore), (2, GameMode::Combat)] {
            let mut w = crate::world::World::default();
            w.switch_mode(mode, true);
            w.interface.mode_requests.clear();
            w.interface.party_picker = status;
            let (ran, _, _) = show_party_picker_gui(&mut w, Vec::new());
            assert!(ran, "the command does not fail");
            assert_eq!(
                w.interface.mode_requests.iter().map(|r| r.mode).collect::<Vec<_>>(),
                [GameMode::PartyPicker],
                "status {status}, mode {mode:?}"
            );
            assert_eq!(w.interface.party_picker, status, "the status is not touched");
        }
    }

    /// Runs `cells` pushed in order, then each of `commands` (with its argument count), then `Retn` in `w`: whether the run
    /// succeeded and the stack left.
    fn run_party_picker_status(
        w: &mut crate::world::World,
        cells: &[Value],
        commands: &[(u16, u8)],
    ) -> (bool, Vec<Value>) {
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.extend(commands.iter().map(|&(command, args)| Op::Action { command, args }));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let ran = machine.run(&script, &mut Functions::new(w)).is_ok();
        (ran, machine.stack().to_vec())
    }

    /// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660 pops one int (StackPopInteger, CALL 0x00A2F3C0 at 0x00663673)
    /// and no more: the cell under it stays, and the command's arity is 1.
    #[test]
    fn set_party_picker_gui_status_0x00663660_pops_one_int() {
        use crate::scripting::commands::SET_PARTY_PICKER_GUI_STATUS;
        let mut w = crate::world::World::default();
        let (ran, stack) = run_party_picker_status(
            &mut w,
            &[Value::String("kept".into()), I(2)],
            &[(SET_PARTY_PICKER_GUI_STATUS, 1)],
        );
        assert!(ran, "the command does not fail");
        assert_eq!(stack, [Value::String("kept".into())]);
        assert_eq!(super::arity(SET_PARTY_PICKER_GUI_STATUS), Some(1));
    }

    /// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660 stores the int as given in the party's attribute (+0x74, the
    /// setter at 0x0066369D), with no clamp: GetPartyPickerGUIStatus (0x006636B0, `Attribute::Get` on party+0x74) answers it
    /// back for 0, 2, a negative or any other value.
    #[test]
    fn set_party_picker_gui_status_0x00663660_stores_the_int_as_given() {
        use crate::scripting::commands::{GET_PARTY_PICKER_GUI_STATUS, SET_PARTY_PICKER_GUI_STATUS};
        for status in [0, 1, 2, 3, -5, 1000] {
            let mut w = crate::world::World::default();
            let (ran, stack) = run_party_picker_status(
                &mut w,
                &[I(status)],
                &[(SET_PARTY_PICKER_GUI_STATUS, 1), (GET_PARTY_PICKER_GUI_STATUS, 0)],
            );
            assert!(ran, "status {status}");
            assert_eq!(stack, [I(status)], "GetPartyPickerGUIStatus answers what was set");
            assert_eq!(w.interface.party_picker, status);
        }
    }

    /// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660: the attribute holds one value, so a second call replaces the
    /// first.
    #[test]
    fn set_party_picker_gui_status_0x00663660_a_later_call_replaces_the_status() {
        use crate::scripting::commands::{GET_PARTY_PICKER_GUI_STATUS, SET_PARTY_PICKER_GUI_STATUS};
        let mut w = crate::world::World::default();
        let (ran, stack) = run_party_picker_status(
            &mut w,
            &[I(1), I(2)],
            &[
                (SET_PARTY_PICKER_GUI_STATUS, 1),
                (SET_PARTY_PICKER_GUI_STATUS, 1),
                (GET_PARTY_PICKER_GUI_STATUS, 0),
            ],
        );
        assert!(ran);
        assert_eq!(stack, [I(1)], "the second call's value, the cell pushed first");
        assert_eq!(w.interface.party_picker, 1);
    }

    /// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660 answers 0 on success (`XOR EAX, EAX` at 0x0066369F) and pushes
    /// nothing: the script runs on to what follows.
    #[test]
    fn set_party_picker_gui_status_0x00663660_returns_zero_and_pushes_nothing() {
        use crate::scripting::commands::SET_PARTY_PICKER_GUI_STATUS;
        let mut w = crate::world::World::default();
        let (ran, stack) = run_party_picker_status(&mut w, &[I(2)], &[(SET_PARTY_PICKER_GUI_STATUS, 1)]);
        assert!(ran, "the command does not fail");
        assert!(stack.is_empty(), "{stack:?}");
    }

    /// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660: a top cell that is no int, or an empty stack, fails the pop
    /// (`JNZ` at 0x0066367A not taken) and the command answers -639 (0xFFFFFD81, 0x0066367C) before the store: the script
    /// fails and the status set before stays.
    #[test]
    fn set_party_picker_gui_status_0x00663660_fails_without_an_int_and_keeps_the_status() {
        use crate::scripting::commands::SET_PARTY_PICKER_GUI_STATUS;
        for cells in [vec![Value::Float(2.0)], vec![Value::String("2".into())], Vec::new()] {
            let mut w = crate::world::World::default();
            w.interface.party_picker = 2;
            let (ran, _) = run_party_picker_status(&mut w, &cells, &[(SET_PARTY_PICKER_GUI_STATUS, 1)]);
            assert!(!ran, "{cells:?}: the script fails");
            assert_eq!(w.interface.party_picker, 2, "{cells:?}: the status is kept");
        }
    }

    /// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 pops nothing (no StackPop call in 0x006636B0..0x006636DF): the
    /// cells under the call stay beneath its answer, and the command's arity is 0.
    #[test]
    fn get_party_picker_gui_status_0x006636b0_takes_no_argument() {
        use crate::scripting::commands::GET_PARTY_PICKER_GUI_STATUS;
        let mut w = crate::world::World::default();
        w.interface.party_picker = 2;
        let (ran, stack) = run_party_picker_status(
            &mut w,
            &[I(7), Value::String("kept".into())],
            &[(GET_PARTY_PICKER_GUI_STATUS, 0)],
        );
        assert!(ran, "the command does not fail");
        assert_eq!(stack, [I(7), Value::String("kept".into()), I(2)]);
        assert_eq!(super::arity(GET_PARTY_PICKER_GUI_STATUS), Some(0));
    }

    /// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 pushes one int, the party's status (`Attribute::Get` on
    /// party+0x74 at 0x006636C0, pushed at 0x006636CC), as it was stored, with no mapping or clamp.
    #[test]
    fn get_party_picker_gui_status_0x006636b0_pushes_the_stored_status() {
        use crate::scripting::commands::GET_PARTY_PICKER_GUI_STATUS;
        for status in [0, 1, 2, 3, -5, 1000] {
            let mut w = crate::world::World::default();
            w.interface.party_picker = status;
            let (ran, stack) = run_party_picker_status(&mut w, &[], &[(GET_PARTY_PICKER_GUI_STATUS, 0)]);
            assert!(ran, "status {status}");
            assert_eq!(stack, [I(status)], "status {status}");
        }
    }

    /// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 reads the attribute SetPartyPickerGUIStatus (0x00663660) writes
    /// (both on party+0x74): a set then a get in one script answers the value set.
    #[test]
    fn get_party_picker_gui_status_0x006636b0_answers_what_set_stored() {
        use crate::scripting::commands::{GET_PARTY_PICKER_GUI_STATUS, SET_PARTY_PICKER_GUI_STATUS};
        let mut w = crate::world::World::default();
        let (ran, stack) = run_party_picker_status(
            &mut w,
            &[I(-3)],
            &[(SET_PARTY_PICKER_GUI_STATUS, 1), (GET_PARTY_PICKER_GUI_STATUS, 0)],
        );
        assert!(ran);
        assert_eq!(stack, [I(-3)]);
    }

    /// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 only reads (0x006636C0): two calls push the same value, and the
    /// status is unchanged after.
    #[test]
    fn get_party_picker_gui_status_0x006636b0_reading_changes_nothing() {
        use crate::scripting::commands::GET_PARTY_PICKER_GUI_STATUS;
        let mut w = crate::world::World::default();
        w.interface.party_picker = 2;
        let get = (GET_PARTY_PICKER_GUI_STATUS, 0);
        let (ran, stack) = run_party_picker_status(&mut w, &[], &[get, get]);
        assert!(ran);
        assert_eq!(stack, [I(2), I(2)]);
        assert_eq!(w.interface.party_picker, 2);
    }

    /// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 answers 0 after a push that takes (0x006636D1..0x006636DA): the
    /// script runs on to what follows.
    #[test]
    fn get_party_picker_gui_status_0x006636b0_returns_zero_and_the_script_goes_on() {
        use crate::scripting::commands::GET_PARTY_PICKER_GUI_STATUS;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut w = crate::world::World::default();
        w.interface.party_picker = 1;
        let ops = vec![
            Op::Action {
                command: GET_PARTY_PICKER_GUI_STATUS,
                args: 0,
            },
            Op::Const(I(9)),
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let ran = machine.run(&script, &mut Functions::new(&mut w));
        assert!(ran.is_ok(), "the command does not fail");
        assert_eq!(
            machine.stack().to_vec(),
            [I(1), I(9)],
            "the instruction after the call ran"
        );
    }

    /// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0 only files the request (`GameModeController::SetGameMode` 0x006414A0
    /// switches nothing): the mode is unchanged after the call, and the controller's update takes it.
    #[test]
    fn show_party_picker_gui_0x006635e0_switches_nothing_in_the_call() {
        use super::GameMode;
        let mut w = crate::world::World::default();
        let (ran, _, _) = show_party_picker_gui(&mut w, Vec::new());
        assert!(ran, "the command does not fail");
        assert_eq!(w.interface.game_mode, GameMode::Explore, "filed, not switched");
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::PartyPicker, "the update takes it");
    }

    /// 0x007183A0's `SetGameMode(0xC, 0, 0)` (CALL 0x006414A0 at 0x007183B1) appends to the controller's stack, first in
    /// first out: a request already filed stays ahead of the picker's.
    #[test]
    fn show_party_picker_message_0x007183a0_queues_behind_an_earlier_request() {
        use super::GameMode;
        let mut w = crate::world::World::default();
        w.interface.set_game_mode(GameMode::Movie, false);
        let (ran, _, _) = show_party_picker_gui(&mut w, Vec::new());
        assert!(ran, "the command does not fail");
        assert_eq!(
            w.interface.mode_requests.iter().map(|r| r.mode).collect::<Vec<_>>(),
            [GameMode::Movie, GameMode::PartyPicker]
        );
    }

    /// `CCModule::ForScript_LinkAreaMiniMaps` 0x00602AF0: the pair, built from the two strings as given (0x00602B24), goes
    /// on the end of the module's list (0x00602B38): the script's first string first, case kept.
    #[test]
    fn link_area_mini_maps_0x00602af0_appends_the_pair_in_order_as_given() {
        let (mut w, _) = crate::test_support::world();
        link(&mut w, "Lot100AR", "lot101ar");
        link(&mut w, "B", "A");
        assert_eq!(
            w.interface.minimap_links,
            [pair("Lot100AR", "lot101ar"), pair("B", "A")]
        );
    }

    /// `CCModule::ForScript_LinkAreaMiniMaps` 0x00602AF0: a plain push_back (0x00602B38), so the same pair given twice
    /// is kept twice.
    #[test]
    fn link_area_mini_maps_0x00602af0_keeps_repeats() {
        let (mut w, _) = crate::test_support::world();
        link(&mut w, "x", "y");
        link(&mut w, "x", "y");
        assert_eq!(w.interface.minimap_links, [pair("x", "y"), pair("x", "y")]);
    }

    /// `CCModule::ForScript_LinkAreaMiniMaps` 0x00602AF0 answers TRUE (`MOV AL, 1` at 0x00602B4E), which the command pushes
    /// for the script, a repeat included.
    #[test]
    fn link_area_mini_maps_0x00602af0_answers_true() {
        let (mut w, _) = crate::test_support::world();
        assert_eq!(link(&mut w, "x", "y"), [I(1)]);
        assert_eq!(link(&mut w, "x", "y"), [I(1)]);
    }

    /// ShowCraftingGUI (0x00663AB0) sends its skill to `HandleMessage_ShowCraftingGUIMessage` (0x0060B300), which makes it
    /// the crafting scene's Skill (0x0060B34D): the request holds it for the screen.
    #[test]
    fn show_crafting_gui_message_0x0060b300_takes_the_skill_as_the_scenes() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, crate::scripting::commands::SHOW_CRAFTING_GUI, &[I(5)]);
        assert_eq!(w.interface.crafting, Some(5));
    }

    /// ShowCraftingGUI (0x00663AB0): a skill of 0 sends no message (`JZ` at 0x00663B1C), so it files no request and an
    /// earlier one stands.
    #[test]
    fn show_crafting_gui_0x00663ab0_sends_nothing_for_skill_zero() {
        use crate::scripting::commands::SHOW_CRAFTING_GUI;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, SHOW_CRAFTING_GUI, &[I(0)]);
        assert_eq!(w.interface.crafting, None);
        crate::test_support::call(&mut w, hero, SHOW_CRAFTING_GUI, &[I(3)]);
        crate::test_support::call(&mut w, hero, SHOW_CRAFTING_GUI, &[I(0)]);
        assert_eq!(w.interface.crafting, Some(3));
    }

    /// ShowCraftingGUI (0x00663AB0): StackPopInteger failing (a cell that is no int, or none) returns -639 (0x00663AFE),
    /// failing the script, before any message is sent.
    #[test]
    fn show_crafting_gui_0x00663ab0_fails_the_script_without_an_int() {
        use crate::scripting::commands::SHOW_CRAFTING_GUI;
        let mut w = crate::world::World::default();
        assert!(run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[]).0.is_err());
        assert!(
            run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[Value::Float(5.0)])
                .0
                .is_err()
        );
        assert!(
            run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[Value::String("5".into())])
                .0
                .is_err()
        );
        assert_eq!(w.interface.crafting, None);
    }

    /// ShowCraftingGUI (0x00663AB0) answers 0 (`XOR EAX, EAX` at 0x00663B66) and pushes nothing for the script.
    #[test]
    fn show_crafting_gui_0x00663ab0_succeeds_and_pushes_nothing() {
        use crate::scripting::commands::SHOW_CRAFTING_GUI;
        let mut w = crate::world::World::default();
        let (result, stack) = run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[I(4)]);
        assert!(result.is_ok());
        assert!(stack.is_empty());
        let (result, stack) = run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[I(0)]);
        assert!(result.is_ok());
        assert!(stack.is_empty());
    }

    /// 0x0060B300 writes the scene's Skill each time (0x0060B34D): of two requests before the screen opens, the later
    /// skill is the one it gets.
    #[test]
    fn show_crafting_gui_message_0x0060b300_keeps_the_last_skill_sent() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, crate::scripting::commands::SHOW_CRAFTING_GUI, &[I(5)]);
        crate::test_support::call(&mut w, hero, crate::scripting::commands::SHOW_CRAFTING_GUI, &[I(9)]);
        assert_eq!(w.interface.crafting, Some(9));
        let skill = crate::game::crafting::handle_message_show_crafting_gui_message(&mut w.interface.crafting, None);
        assert_eq!(skill, Some(9));
    }

    #[test]
    fn set_zoom_level_0x00666790_stores_minus_one_for_nan() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, SET_ZOOM_LEVEL, &[Value::Float(f32::NAN)]);
        assert_eq!(w.interface.camera_zoom, Some(-1.0));
        crate::test_support::call(&mut w, hero, SET_ZOOM_LEVEL, &[Value::Float(0.75)]);
        assert_eq!(w.interface.camera_zoom, Some(0.5));
    }

    /// Runs `cells` (pushed in order, the last on top) then BeginTrainingStep with `args` arguments, then `after`; the
    /// script's result and the stack it leaves.
    fn begin_training_step(
        w: &mut crate::world::World,
        cells: &[Value],
        args: u8,
        after: &[Value],
    ) -> (Result<(), ()>, Vec<Value>) {
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: BEGIN_TRAINING_STEP,
            args,
        });
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let result = machine.run(&script, &mut Functions::new(w)).map_err(|_| ());
        (result, machine.stack().to_vec())
    }

    /// `BeginTrainingStep` (0x00663760): a step (the top cell) that is no int fails the command (-639, `JNZ` at 0x00663775
    /// not taken) and stores nothing.
    #[test]
    fn begin_training_step_0x00663760_fails_on_a_step_that_is_no_int() {
        let (mut w, _) = crate::test_support::world();
        w.interface.gui_highlights[1] = Some(3);
        let (result, _) = begin_training_step(&mut w, &[I(0), I(7), Value::Float(4.0)], 3, &[]);
        assert!(result.is_err());
        assert!(w.interface.tutorials.waiting.is_none());
        assert_eq!(w.interface.gui_highlights[1], Some(3));
    }

    /// `BeginTrainingStep` (0x00663760): an event type (the second cell) that is no int fails the command (-639, `JZ` at
    /// 0x00663794) and stores nothing.
    #[test]
    fn begin_training_step_0x00663760_fails_on_a_type_that_is_no_int() {
        let (mut w, _) = crate::test_support::world();
        w.interface.gui_highlights[1] = Some(3);
        let (result, _) = begin_training_step(&mut w, &[I(0), Value::Float(7.0), I(4)], 3, &[]);
        assert!(result.is_err());
        assert!(w.interface.tutorials.waiting.is_none());
        assert_eq!(w.interface.gui_highlights[1], Some(3));
    }

    /// `BeginTrainingStep` (0x00663760): with three arguments a third cell that is no int fails the command (-639, `JZ` at
    /// 0x006637B5) and stores nothing.
    #[test]
    fn begin_training_step_0x00663760_fails_on_a_third_argument_that_is_no_int() {
        let (mut w, _) = crate::test_support::world();
        let (result, _) = begin_training_step(&mut w, &[Value::Float(9.0), I(7), I(4)], 3, &[]);
        assert!(result.is_err());
        assert!(w.interface.tutorials.waiting.is_none());
    }

    /// `BeginTrainingStep` (0x00663760): the event argument is popped only for more than 2 arguments (`JLE` at 0x006637A2),
    /// else it is 0 (0x0066379B): a cell below the step and the type stays on the stack, and the step waits for any event of
    /// its type.
    #[test]
    fn begin_training_step_0x00663760_pops_its_third_argument_only_for_three() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = begin_training_step(&mut w, &[I(99), I(7), I(4)], 2, &[]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(99)]));
        let waiting = w.interface.tutorials.waiting.unwrap();
        assert_eq!((waiting.step, waiting.kind, waiting.event), (4, 7, None));
        let (_, stack) = begin_training_step(&mut w, &[I(9), I(7), I(4)], 3, &[]);
        assert!(stack.is_empty());
        assert_eq!(w.interface.tutorials.waiting.unwrap().event, Some(9));
    }

    /// `BeginTrainingStep` (0x00663760): with no module (`GetModule` null, `JZ` at 0x006637C8) the arguments are popped and
    /// nothing else is done: no step is stored and the highlights stay.
    #[test]
    fn begin_training_step_0x00663760_does_nothing_without_a_module() {
        let (mut w, _) = crate::test_support::world();
        w.interface.gui_highlights[2] = Some(5);
        let module = w.module();
        w.destroy(module);
        let (result, stack) = begin_training_step(&mut w, &[I(9), I(7), I(4)], 3, &[]);
        assert!(result.is_ok());
        assert!(stack.is_empty());
        assert!(w.interface.tutorials.waiting.is_none());
        assert_eq!(w.interface.gui_highlights[2], Some(5));
    }

    /// The step a BeginTrainingStep(step, kind, arg) leaves the tutorial control waiting on (cells pushed last first).
    fn step_after(w: &mut crate::world::World, step: i32, kind: i32, arg: i32) -> crate::gui::tutorials::Waiting {
        let (result, _) = begin_training_step(w, &[I(arg), I(kind), I(step)], 3, &[]);
        assert!(result.is_ok());
        w.interface.tutorials.waiting.expect("a step is stored")
    }

    /// `ForScript_BeginTrainingStep` (0x00693190, called at 0x006637FD) stores the step given through the step attribute's
    /// setter (slot 0x54 of +0x8C, 0x006931B8).
    #[test]
    fn for_script_begin_training_step_0x00693190_stores_the_step() {
        let (mut w, _) = crate::test_support::world();
        assert_eq!(step_after(&mut w, 4, 7, 9).step, 4);
        assert_eq!(step_after(&mut w, 0, 7, 9).step, 0, "a step of 0 is stored as given");
    }

    /// The event type is stored (+0x9C, 0x00693198) and the argument as the one event that counts (+0xA0, 0x006931A7); an
    /// argument of 0 is any event of the type, as `TutorialControl::SendEvent` reads it.
    #[test]
    fn for_script_begin_training_step_0x00693190_stores_the_event_type_and_argument() {
        let (mut w, _) = crate::test_support::world();
        let waiting = step_after(&mut w, 4, 7, 9);
        assert_eq!((waiting.kind, waiting.event), (7, Some(9)));
        let waiting = step_after(&mut w, 4, 7, 0);
        assert_eq!((waiting.kind, waiting.event), (7, None), "0: any event of the type");
    }

    /// A new step replaces the one before whatever it waited for: the type and argument are written unconditionally.
    #[test]
    fn for_script_begin_training_step_0x00693190_a_new_step_replaces_the_last() {
        let (mut w, _) = crate::test_support::world();
        step_after(&mut w, 4, 7, 9);
        let waiting = step_after(&mut w, 5, 2, 0);
        assert_eq!(
            waiting,
            crate::gui::tutorials::Waiting {
                step: 5,
                kind: 2,
                event: None
            }
        );
    }

    /// Every GUI highlight is turned off (`SetAllGuiHighlights(false)`, 0x006931CC), the first slot to the last.
    #[test]
    fn for_script_begin_training_step_0x00693190_turns_every_highlight_off() {
        let (mut w, _) = crate::test_support::world();
        w.interface.gui_highlights[0] = Some(1);
        w.interface.gui_highlights[GUI_HIGHLIGHTS - 1] = Some(2);
        step_after(&mut w, 4, 7, 9);
        assert_eq!(w.interface.gui_highlights, [None; GUI_HIGHLIGHTS]);
    }

    /// Nothing else changes: the training mode (+0x88), the completed sessions and the pause are as they were (the function
    /// writes only +0x8C, +0x9C, +0xA0 and the highlights).
    #[test]
    fn for_script_begin_training_step_0x00693190_changes_nothing_else() {
        let (mut w, _) = crate::test_support::world();
        w.interface.training_mode = 3;
        w.interface.completed_training = 0b10;
        assert!(w.set_paused(true));
        step_after(&mut w, 4, 7, 9);
        assert_eq!((w.interface.training_mode, w.interface.completed_training), (3, 0b10));
        assert!(w.paused());
    }

    /// `BeginTrainingStep` (0x00663760) answers 0 (`XOR EAX,EAX` at 0x00663802) and pushes nothing: the script goes on.
    #[test]
    fn begin_training_step_0x00663760_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = begin_training_step(&mut w, &[I(0), I(7), I(4)], 3, &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }

    /// `HighlightGuiElement` (0x00663D30, command 848): the argument is popped only for more than 1 argument (`00663d5e JLE`),
    /// else it is 0.
    #[test]
    fn highlight_gui_element_0x00663d30_pops_its_argument_only_for_two() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert_eq!(crate::test_support::call(&mut w, hero, 848, &[I(2)]), []);
        assert_eq!(w.interface.gui_highlights[2], Some(0));
        crate::test_support::call(&mut w, hero, 848, &[I(3), I(5)]);
        assert_eq!(w.interface.gui_highlights[3], Some(5));
    }

    /// `HighlightGuiElement` (0x00663D30) reaches every slot of the gui's array, which the constructor (0x00613B40) makes 0x20
    /// long: the last, 0x1F, is set as `SetGuiHighlight` (0x0060EA60) bounds an index by the array's count.
    #[test]
    fn highlight_gui_element_0x00663d30_reaches_the_arrays_last_slot() {
        /// Fixture: the last of the array's 0x20 slots.
        const LAST_SLOT: usize = 0x1F;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let element = i32::try_from(LAST_SLOT).expect("a small index");
        crate::test_support::call(&mut w, hero, 848, &[I(element), I(4)]);
        assert_eq!(w.interface.gui_highlights[LAST_SLOT], Some(4));
    }

    /// Runs `HighlightGuiElement` (848) in a script: `cells` pushed in order (the last is the top: the element), the action
    /// called with `args` arguments, then `after` pushed; the script's result and the stack left.
    fn highlight_gui_element(
        w: &mut crate::world::World,
        cells: &[Value],
        args: u8,
        after: &[Value],
    ) -> (Result<(), ()>, Vec<Value>) {
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: HIGHLIGHT_GUI_ELEMENT,
            args,
        });
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let result = machine.run(&script, &mut Functions::new(w)).map_err(|_| ());
        (result, machine.stack().to_vec())
    }

    /// `HighlightGuiElement` (0x00663D30): an element (the top cell) that is no int fails the command (-639, `JNZ` at
    /// 0x00663D45 not taken) and highlights nothing.
    #[test]
    fn highlight_gui_element_0x00663d30_fails_on_an_element_that_is_no_int() {
        let (mut w, _) = crate::test_support::world();
        let (result, _) = highlight_gui_element(&mut w, &[I(5), Value::Float(2.0)], 2, &[]);
        assert!(result.is_err());
        assert!(w.interface.gui_highlights.iter().all(Option::is_none));
    }

    /// `HighlightGuiElement` (0x00663D30): with two arguments an argument that is no int fails the command (-639, `JZ` at
    /// 0x00663D71) before `SetGuiHighlight` is called: the element's slot stays off.
    #[test]
    fn highlight_gui_element_0x00663d30_fails_on_an_argument_that_is_no_int() {
        let (mut w, _) = crate::test_support::world();
        let (result, _) = highlight_gui_element(&mut w, &[Value::Float(5.0), I(2)], 2, &[]);
        assert!(result.is_err());
        assert_eq!(w.interface.gui_highlights[2], None);
    }

    /// `HighlightGuiElement` (0x00663D30): with one argument the cell below the element is not popped (`JLE` at 0x00663D5E)
    /// and the argument is 0 (0x00663D57).
    #[test]
    fn highlight_gui_element_0x00663d30_leaves_the_cell_below_for_one_argument() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = highlight_gui_element(&mut w, &[I(99), I(2)], 1, &[]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(99)]));
        assert_eq!(w.interface.gui_highlights[2], Some(0));
    }

    /// `HighlightGuiElement` (0x00663D30) always passes the flag on (`PUSH 0x1` at 0x00663D8B): an argument of 0 leaves the
    /// slot on with 0, never off.
    #[test]
    fn highlight_gui_element_0x00663d30_never_turns_a_slot_off() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(3), I(5)]);
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(3), I(0)]);
        assert_eq!(w.interface.gui_highlights[3], Some(0));
    }

    /// `HighlightGuiElement` (0x00663D30) answers 0 (`XOR EAX,EAX` at 0x00663D93) and pushes nothing: the script goes on.
    #[test]
    fn highlight_gui_element_0x00663d30_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = highlight_gui_element(&mut w, &[I(3), I(2)], 2, &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }

    /// A plot manager holding one plot, found by its GUID or its resref (`PlotManager::FindPlot` 0x0075E850).
    struct StoryPlots;

    /// Fixture: the one plot's GUID.
    const STORY_GUID: &str = "0123456789ABCDEF0123456789ABCDEF";
    /// Fixture: the one plot's resref.
    const STORY_RESREF: &str = "plt_story";

    impl crate::world::game::Data for StoryPlots {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn plot(&self, plot: &str) -> Option<std::sync::Arc<crate::world::plots::PlotData>> {
            (plot == STORY_GUID || plot == STORY_RESREF).then(|| {
                std::sync::Arc::new(crate::world::plots::PlotData {
                    guid: STORY_GUID.into(),
                    resref: STORY_RESREF.into(),
                    ..crate::world::plots::PlotData::default()
                })
            })
        }
    }

    /// Runs `SetStoryPlot` (750) over `cell` with the plots above, then pushes `after`: the result and the stack left.
    fn set_story_plot(w: &mut crate::world::World, cell: Value, after: &[Value]) -> (Result<(), ()>, Vec<Value>) {
        use crate::scripting::commands::SET_STORY_PLOT;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops = vec![
            Op::Const(cell),
            Op::Action {
                command: SET_STORY_PLOT,
                args: 1,
            },
        ];
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut functions = Functions::new(w);
        functions.data = Some(&StoryPlots);
        let result = machine.run(&script, &mut functions).map_err(|_| ());
        (result, machine.stack().to_vec())
    }

    fn string(s: &str) -> Value {
        Value::String(std::sync::Arc::from(s))
    }

    /// `SetStoryPlot` (0x00663DA0): a cell that is no string fails the command (-639, `JNZ` at 0x00663DF3 not taken) and the
    /// story plot stays.
    #[test]
    fn set_story_plot_0x00663da0_fails_on_a_cell_that_is_no_string() {
        let (mut w, _) = crate::test_support::world();
        w.interface.story_plot = "old".into();
        let (result, _) = set_story_plot(&mut w, I(3), &[]);
        assert!(result.is_err());
        assert_eq!(w.interface.story_plot, "old");
    }

    /// `SetStoryPlot` (0x00663DA0): a plot named by its resref or by its GUID is the story plot, kept as its resref
    /// (`ForScript_GetPlotResRef` 0x0075F070, `Journal::SetStoryPlot` 0x0064DBA0).
    #[test]
    fn set_story_plot_0x00663da0_keeps_the_plots_resref_by_guid_or_resref() {
        let (mut w, _) = crate::test_support::world();
        let (result, _) = set_story_plot(&mut w, string(STORY_RESREF), &[]);
        assert!(result.is_ok());
        assert_eq!(w.interface.story_plot, STORY_RESREF);
        w.interface.story_plot.clear();
        let (result, _) = set_story_plot(&mut w, string(STORY_GUID), &[]);
        assert!(result.is_ok());
        assert_eq!(w.interface.story_plot, STORY_RESREF);
    }

    /// `SetStoryPlot` (0x00663DA0): a plot not known leaves `ForScript_GetPlotResRef`'s string empty (0x0075F0CE), which
    /// the journal takes all the same: the story plot is cleared.
    #[test]
    fn set_story_plot_0x00663da0_clears_the_story_plot_for_a_plot_not_known() {
        let (mut w, _) = crate::test_support::world();
        w.interface.story_plot = STORY_RESREF.into();
        let (result, _) = set_story_plot(&mut w, string("plt_other"), &[]);
        assert!(result.is_ok());
        assert_eq!(w.interface.story_plot, "");
    }

    /// `SetStoryPlot` (0x00663DA0): with no party (`GetParty` 0x005D57C0 null, `JZ` at 0x00663E1A) nothing is stored.
    #[test]
    fn set_story_plot_0x00663da0_stores_nothing_without_a_party() {
        let (mut w, _) = crate::test_support::world();
        w.interface.story_plot = "old".into();
        let party = w.party();
        w.destroy(party);
        let (result, _) = set_story_plot(&mut w, string(STORY_RESREF), &[]);
        assert!(result.is_ok());
        assert_eq!(w.interface.story_plot, "old");
    }

    /// `SetStoryPlot` (0x00663DA0): with no module there is no journal (`GetJournal` 0x005D5810 null, `JZ` at 0x00663E31):
    /// nothing is stored.
    #[test]
    fn set_story_plot_0x00663da0_stores_nothing_without_a_module() {
        let (mut w, _) = crate::test_support::world();
        w.interface.story_plot = "old".into();
        let module = w.module();
        w.destroy(module);
        let (result, _) = set_story_plot(&mut w, string(STORY_RESREF), &[]);
        assert!(result.is_ok());
        assert_eq!(w.interface.story_plot, "old");
    }

    /// `SetStoryPlot` (0x00663DA0) answers 0 (`XOR EAX,EAX` at 0x00663E65) and pushes nothing: the script goes on.
    #[test]
    fn set_story_plot_0x00663da0_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = set_story_plot(&mut w, string(STORY_RESREF), &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }

    /// Runs `CloseQuestGroup` (846) over `cell`, then pushes `after`: the result and the stack left.
    fn close_quest_group(w: &mut crate::world::World, cell: Value, after: &[Value]) -> (Result<(), ()>, Vec<Value>) {
        quest_command(w, crate::scripting::commands::CLOSE_QUEST_GROUP, cell, after)
    }

    /// Runs `RemoveQuest` (850) over `cell`, then pushes `after`: the result and the stack left.
    fn remove_quest(w: &mut crate::world::World, cell: Value, after: &[Value]) -> (Result<(), ()>, Vec<Value>) {
        quest_command(w, crate::scripting::commands::REMOVE_QUEST, cell, after)
    }

    /// Runs the one-string journal command `command` over `cell`, then pushes `after`: the result and the stack left.
    fn quest_command(
        w: &mut crate::world::World,
        command: u16,
        cell: Value,
        after: &[Value],
    ) -> (Result<(), ()>, Vec<Value>) {
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops = vec![Op::Const(cell), Op::Action { command, args: 1 }];
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let result = machine.run(&script, &mut Functions::new(w)).map_err(|_| ());
        (result, machine.stack().to_vec())
    }

    /// Fixture: a top-level entry of the journal's active list, filed under `group`.
    fn listed(w: &mut crate::world::World, resref: &str, group: &str) {
        w.journal.active.push(crate::world::plots::journal::JournalEntry {
            resref: resref.into(),
            group: group.into(),
            ..Default::default()
        });
    }

    fn active(w: &crate::world::World) -> Vec<&str> {
        w.journal.active.iter().map(|e| e.resref.as_str()).collect()
    }

    fn completed(w: &crate::world::World) -> Vec<&str> {
        w.journal.completed.iter().map(|e| e.resref.as_str()).collect()
    }

    /// `CloseQuestGroup` (0x00663F00): a cell that is no string fails the command (-639, `JNZ` at 0x00663F52 not taken) and
    /// nothing is completed.
    #[test]
    fn close_quest_group_0x00663f00_fails_on_a_cell_that_is_no_string() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        let (result, _) = close_quest_group(&mut w, I(3), &[]);
        assert!(result.is_err());
        assert_eq!(active(&w), ["quest"]);
        assert!(w.journal.completed.is_empty());
    }

    /// `CloseQuestGroup` (0x00663F00): with no module there is no journal (`GetJournal` 0x005D5810 null, `JZ` at 0x00663F7B):
    /// nothing is completed.
    #[test]
    fn close_quest_group_0x00663f00_completes_nothing_without_a_module() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        let module = w.module();
        w.destroy(module);
        let (result, _) = close_quest_group(&mut w, string("quest"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["quest"]);
        assert!(w.journal.completed.is_empty());
    }

    /// `CloseQuestGroup` (0x00663F00): a name among the journal's plot groups (`IsInPlotGroups`, CALL at 0x00663F84) completes
    /// every entry filed under it (`CompletePlotGroup` 0x006F5DA0); an entry of another group stays.
    #[test]
    fn close_quest_group_0x00663f00_completes_a_groups_entries() {
        let (mut w, _) = crate::test_support::world();
        w.journal.add_plot_group("grp", 0);
        listed(&mut w, "a", "grp");
        listed(&mut w, "b", "other");
        listed(&mut w, "c", "grp");
        let (result, _) = close_quest_group(&mut w, string("grp"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["b"]);
        assert_eq!(completed(&w), ["a", "c"]);
        assert!(w.journal.completed.iter().all(|e| e.completed));
    }

    /// `CloseQuestGroup` (0x00663F00): `IsInPlotGroups` matches the group without case (0x006EBAC0), but `CompletePlotGroup`
    /// (0x006F5DA0) takes the name as given and matches entries' groups exactly: an entry filed under another case stays, and
    /// the name is not taken as a plot either.
    #[test]
    fn close_quest_group_0x00663f00_a_group_found_without_case_completes_exact_matches() {
        let (mut w, _) = crate::test_support::world();
        w.journal.add_plot_group("grp", 0);
        listed(&mut w, "a", "grp");
        listed(&mut w, "GRP", "");
        listed(&mut w, "b", "GRP");
        let (result, _) = close_quest_group(&mut w, string("GRP"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["a", "GRP"]);
        assert_eq!(completed(&w), ["b"]);
    }

    /// `CloseQuestGroup` (0x00663F00): a name that is no group is one plot, completed (`CompletePlot` 0x006F5380, CALL at
    /// 0x00663FA2): marked completed and moved to the completed list.
    #[test]
    fn close_quest_group_0x00663f00_completes_a_plot_that_is_no_group() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        listed(&mut w, "other", "");
        let (result, _) = close_quest_group(&mut w, string("quest"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["other"]);
        assert_eq!(completed(&w), ["quest"]);
        assert!(w.journal.completed[0].completed);
    }

    /// `CloseQuestGroup` (0x00663F00) passes both completes the event flag 0 (`PUSH 0x0` at 0x00663F8B): neither a group's
    /// entries nor a single plot queue the plot-completed event.
    #[test]
    fn close_quest_group_0x00663f00_queues_no_plot_completed_event() {
        let (mut w, _) = crate::test_support::world();
        w.journal.add_plot_group("grp", 0);
        listed(&mut w, "a", "grp");
        listed(&mut w, "quest", "");
        let (group, _) = close_quest_group(&mut w, string("grp"), &[]);
        let (plot, _) = close_quest_group(&mut w, string("quest"), &[]);
        assert!(group.is_ok() && plot.is_ok());
        assert_eq!(completed(&w), ["a", "quest"]);
        assert!(!w.has_queued(crate::world::plots::PLOT_COMPLETED));
    }

    /// `CloseQuestGroup` (0x00663F00) answers 0 (`XOR EAX,EAX` at 0x00663FB8) and pushes nothing: the script goes on.
    #[test]
    fn close_quest_group_0x00663f00_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = close_quest_group(&mut w, string("quest"), &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }

    /// `RemoveQuest` (0x00663FE0): a cell that is no string fails the command (-639, `JNZ` at 0x00664032 not taken) and
    /// nothing is removed.
    #[test]
    fn remove_quest_0x00663fe0_fails_on_a_cell_that_is_no_string() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        let (result, _) = remove_quest(&mut w, I(3), &[]);
        assert!(result.is_err());
        assert_eq!(active(&w), ["quest"]);
    }

    /// `RemoveQuest` (0x00663FE0): with no module there is no journal (`GetJournal` 0x005D5810 null, `JZ` at 0x0066405B):
    /// nothing is removed.
    #[test]
    fn remove_quest_0x00663fe0_removes_nothing_without_a_module() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        let module = w.module();
        w.destroy(module);
        let (result, _) = remove_quest(&mut w, string("quest"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["quest"]);
    }

    /// `RemoveQuest` (0x00663FE0): a name among the journal's plot groups (`IsInPlotGroups`, CALL at 0x00664064, without
    /// case) does nothing (`JNZ` at 0x0066406B): an entry of that name, or filed under it, stays.
    #[test]
    fn remove_quest_0x00663fe0_leaves_a_group_alone() {
        let (mut w, _) = crate::test_support::world();
        w.journal.add_plot_group("grp", 0);
        listed(&mut w, "GRP", "");
        listed(&mut w, "a", "GRP");
        let (result, _) = remove_quest(&mut w, string("GRP"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["GRP", "a"]);
    }

    /// `RemoveQuest` (0x00663FE0): any other name goes to `Journal::RemovePlot` (0x006EF5E0, CALL at 0x00664074): the first
    /// entry of that resref, exactly, out of each of the three lists; another entry, or one of the name in another case, stays.
    #[test]
    fn remove_quest_0x00663fe0_removes_the_plot_from_each_list() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        listed(&mut w, "QUEST", "");
        listed(&mut w, "other", "");
        let entry = |resref: &str| crate::world::plots::journal::JournalEntry {
            resref: resref.into(),
            ..Default::default()
        };
        w.journal.completed = vec![entry("quest"), entry("done")];
        w.journal.bare = vec![entry("quest"), entry("quest")];
        let (result, _) = remove_quest(&mut w, string("quest"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["QUEST", "other"]);
        assert_eq!(completed(&w), ["done"]);
        let bare: Vec<&str> = w.journal.bare.iter().map(|e| e.resref.as_str()).collect();
        assert_eq!(bare, ["quest"]);
    }

    /// `RemoveQuest` (0x00663FE0) answers 0 (`XOR EAX,EAX` at 0x0066408A) and pushes nothing: the script goes on.
    #[test]
    fn remove_quest_0x00663fe0_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = remove_quest(&mut w, string("quest"), &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }

    /// Runs `SetSoundSet` (182) with `cells` pushed in order (the last is the top: the creature), then pushes `after`: the
    /// result and the stack left. The loads asked before are cleared first, so `sound_set_loads` holds this call's alone.
    fn set_sound_set(w: &mut crate::world::World, cells: &[Value], after: &[Value]) -> (Result<(), ()>, Vec<Value>) {
        use crate::scripting::commands::SET_SOUND_SET;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        w.sound_set_loads.clear();
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_SOUND_SET,
            args: 2,
        });
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let result = machine.run(&script, &mut Functions::new(w)).map_err(|_| ());
        (result, machine.stack().to_vec())
    }

    /// The creature's set and default set, "" for none.
    fn sound_sets(w: &crate::world::World, o: u32) -> (String, String) {
        use crate::world::creature::{DEFAULT_SOUND_SET, SOUND_SET};
        let o = w.get(o).expect("the object");
        let read = |key: &str| o.strings.get(key).cloned().unwrap_or_default();
        (read(SOUND_SET), read(DEFAULT_SOUND_SET))
    }

    /// `SetSoundSet` (0x00664350): a first cell that is no object fails the command (-639, `JNZ` at 0x006643AD not taken):
    /// no set changes and no load is asked.
    #[test]
    fn set_sound_set_0x00664350_fails_on_a_creature_that_is_no_object() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let before = sound_sets(&w, hero);
        let (result, _) = set_sound_set(&mut w, &[string("ss_new"), I(3)], &[]);
        assert!(result.is_err());
        assert_eq!(sound_sets(&w, hero), before);
        assert!(w.sound_set_loads.is_empty());
    }

    /// `SetSoundSet` (0x00664350): a second cell that is no string fails the command (-639, `JNZ` at 0x006643CD not taken):
    /// no set changes and no load is asked.
    #[test]
    fn set_sound_set_0x00664350_fails_on_a_name_that_is_no_string() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let before = sound_sets(&w, hero);
        let (result, _) = set_sound_set(&mut w, &[I(4), Value::Object(hero)], &[]);
        assert!(result.is_err());
        assert_eq!(sound_sets(&w, hero), before);
        assert!(w.sound_set_loads.is_empty());
    }

    /// `SetSoundSet` (0x00664350): an object that is no creature (`GetCreatureById` 0x005D58C0 null, `JZ` at 0x006643F5)
    /// takes nothing.
    #[test]
    fn set_sound_set_0x00664350_does_nothing_for_an_object_that_is_no_creature() {
        let (mut w, _) = crate::test_support::world();
        let chest = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "chest",
            "",
            1,
            crate::math::Vec3::ZERO,
        );
        let (result, _) = set_sound_set(&mut w, &[string("ss_new"), Value::Object(chest)], &[]);
        assert!(result.is_ok());
        assert_eq!(sound_sets(&w, chest), (String::new(), String::new()));
        assert!(w.sound_set_loads.is_empty());
    }

    /// `SetSoundSet` (0x00664350): a creature is given the name as its set and, with the flag 1 (`PUSH 0x1` at 0x006643F7),
    /// as its default (`ForScript_SetSoundSet` 0x006BD0E0: +0x96C, +0x988), and the set's load is asked (0x006BD182).
    #[test]
    fn set_sound_set_0x00664350_gives_a_creature_the_set_and_its_default() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let (result, _) = set_sound_set(&mut w, &[string("ss_new"), Value::Object(hero)], &[]);
        assert!(result.is_ok());
        assert_eq!(sound_sets(&w, hero), ("ss_new".to_owned(), "ss_new".to_owned()));
        assert_eq!(w.sound_set_loads, [(hero, "ss_new".to_owned())]);
    }

    /// `SetSoundSet` (0x00664350) over `ForScript_SetSoundSet` (0x006BD0E0): a name equal to the creature's set (exact, at
    /// 0x006BD12D) changes nothing, the default included, and asks no load; one in another case is a new set.
    #[test]
    fn set_sound_set_0x00664350_the_same_set_changes_nothing() {
        use crate::world::creature::{DEFAULT_SOUND_SET, SOUND_SET};
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let o = w.get_mut(hero).expect("the hero");
        o.strings.insert(SOUND_SET, "ss_a".to_owned());
        o.strings.insert(DEFAULT_SOUND_SET, "ss_b".to_owned());
        let (same, _) = set_sound_set(&mut w, &[string("ss_a"), Value::Object(hero)], &[]);
        assert!(same.is_ok());
        assert_eq!(sound_sets(&w, hero), ("ss_a".to_owned(), "ss_b".to_owned()));
        assert!(w.sound_set_loads.is_empty());
        let (other_case, _) = set_sound_set(&mut w, &[string("SS_A"), Value::Object(hero)], &[]);
        assert!(other_case.is_ok());
        assert_eq!(sound_sets(&w, hero), ("SS_A".to_owned(), "SS_A".to_owned()));
        assert_eq!(w.sound_set_loads, [(hero, "SS_A".to_owned())]);
    }

    /// `SetSoundSet` (0x00664350) over `ForScript_SetSoundSet` (0x006BD0E0): an empty name is stored as the set and the
    /// default, but loads nothing (0x006BD173).
    #[test]
    fn set_sound_set_0x00664350_an_empty_name_is_stored_and_loads_nothing() {
        use crate::world::creature::SOUND_SET;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.get_mut(hero)
            .expect("the hero")
            .strings
            .insert(SOUND_SET, "ss_a".to_owned());
        let (result, _) = set_sound_set(&mut w, &[string(""), Value::Object(hero)], &[]);
        assert!(result.is_ok());
        assert_eq!(sound_sets(&w, hero), (String::new(), String::new()));
        assert!(w.sound_set_loads.is_empty());
    }

    /// `SetSoundSet` (0x00664350) answers 0 (`XOR EAX,EAX` at 0x00664412) and pushes nothing: the script goes on.
    #[test]
    fn set_sound_set_0x00664350_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let (result, stack) = set_sound_set(&mut w, &[string("ss_new"), Value::Object(hero)], &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }

    /// `SetGuiHighlight` (0x0060EA60): an index below the array's count (`JNC` at 0x0060EA87) has its `Highlight` set to the
    /// flag, which `HighlightGuiElement` passes as true (`PUSH 0x1` at 0x00663D8B), and its `HighlightArg` to the argument.
    #[test]
    fn set_gui_highlight_0x0060ea60_turns_an_in_range_slot_on_with_its_argument() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(6), I(9)]);
        assert_eq!(w.interface.gui_highlights[6], Some(9));
    }

    /// `SetGuiHighlight` (0x0060EA60): the argument's write (0x0060EACF) replaces the slot's earlier one.
    #[test]
    fn set_gui_highlight_0x0060ea60_replaces_a_slots_argument() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(4), I(2)]);
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(4), I(8)]);
        assert_eq!(w.interface.gui_highlights[4], Some(8));
    }

    /// `SetGuiHighlight` (0x0060EA60): an index at the count or past it, compared unsigned (`JNC` at 0x0060EA87), writes
    /// nothing, a negative one included.
    #[test]
    fn set_gui_highlight_0x0060ea60_writes_nothing_past_the_count_or_for_a_negative_index() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let count = i32::try_from(GUI_HIGHLIGHTS).expect("a small count");
        for index in [count, count + 1, -1, i32::MIN] {
            crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(index), I(3)]);
        }
        assert!(w.interface.gui_highlights.iter().all(Option::is_none));
    }

    /// `SetGuiHighlight` (0x0060EA60): only the indexed slot is written; the others keep their flag and argument.
    #[test]
    fn set_gui_highlight_0x0060ea60_leaves_the_other_slots() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(1), I(5)]);
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(2), I(7)]);
        let mut expected = [None; GUI_HIGHLIGHTS];
        expected[1] = Some(5);
        expected[2] = Some(7);
        assert_eq!(w.interface.gui_highlights, expected);
    }

    /// `SetAllGuiHighlights` (0x0060EAE0) calls `SetGuiHighlight` (0x0060EA60) for every slot with the flag off and argument 0:
    /// `BeginTrainingStep` (0x00663760) leaves each slot off, and a slot highlighted after takes its new argument.
    #[test]
    fn set_gui_highlight_0x0060ea60_off_for_every_slot_under_begin_training_step() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(0), I(5)]);
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(9), I(1)]);
        crate::test_support::call(&mut w, hero, BEGIN_TRAINING_STEP, &[I(1), I(2), I(0)]);
        assert_eq!(w.interface.gui_highlights, [None; GUI_HIGHLIGHTS]);
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(9), I(3)]);
        assert_eq!(w.interface.gui_highlights[9], Some(3));
    }

    /// `SetAllGuiHighlights` (0x0060EAE0): the loop (0x0060EB10..0x0060EB20) runs to the array's count, so the last slot,
    /// 0x1F, is cleared with the first.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_clears_up_to_the_last_slot() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        highlight_every_slot(&mut w, hero);
        crate::test_support::call(&mut w, hero, BEGIN_TRAINING_STEP, &[I(1), I(2), I(0)]);
        assert_eq!(w.interface.gui_highlights[0], None);
        assert_eq!(w.interface.gui_highlights[GUI_HIGHLIGHTS - 1], None);
    }

    /// `ForScript_BeginTrainingStep` (0x00693190) calls `SetAllGuiHighlights(false)` (`PUSH 0x0` at 0x006931CA): every slot
    /// off, whatever flag and argument it had.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_turns_every_slot_off_under_begin_training_step() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        highlight_every_slot(&mut w, hero);
        crate::test_support::call(&mut w, hero, BEGIN_TRAINING_STEP, &[I(4), I(7), I(9)]);
        assert_eq!(w.interface.gui_highlights, [None; GUI_HIGHLIGHTS]);
    }

    /// `ForScript_SetTrainingMode` (0x00692E90) ending a session calls `SetAllGuiHighlights(false)` (ESI 0 at 0x0069307A):
    /// every slot off.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_turns_every_slot_off_when_a_session_ends() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.interface.tutorials.show = true;
        crate::test_support::call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        assert_eq!(w.interface.training_mode, 3);
        highlight_every_slot(&mut w, hero);
        crate::test_support::call(&mut w, hero, SET_TRAINING_MODE, &[I(0)]);
        assert_eq!(w.interface.gui_highlights, [None; GUI_HIGHLIGHTS]);
    }

    /// `ForScript_SetTrainingMode` (0x00692E90): the same mode again returns before the ending's branch (0x00693064), so
    /// `SetAllGuiHighlights` is not called and the highlights stay.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_not_called_for_the_same_training_mode() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.interface.tutorials.show = true;
        crate::test_support::call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        highlight_every_slot(&mut w, hero);
        let before = w.interface.gui_highlights;
        crate::test_support::call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        assert_eq!(w.interface.gui_highlights, before);
    }

    /// `SetCheatUsedFlag` (0x00665890 over 0x00643570) takes no argument: a cell already on the stack stays there, nothing
    /// is pushed (`RET 0x8` after `XOR EAX,EAX`, 0x006658A4), and the script goes on.
    #[test]
    fn set_cheat_used_flag_0x00643570_pops_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let left = crate::test_support::call_counted(&mut w, hero, SET_CHEAT_USED_FLAG, &[I(5)], 0);
        assert_eq!(left, [I(5)]);
    }

    /// The version struct's cheat byte (0x3E87) is written 1 (`MOV byte ptr [ESP+0xb],0x1` at 0x006435B0, `SetUInt8` at
    /// 0x006435B5): the game's cheat flag is set.
    #[test]
    fn set_cheat_used_flag_0x00643570_sets_the_flag() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert!(!w.interface.cheat_used);
        crate::test_support::call(&mut w, hero, SET_CHEAT_USED_FLAG, &[]);
        assert!(w.interface.cheat_used);
    }

    /// The byte is only ever written 1, never read first: a second call leaves the flag set.
    #[test]
    fn set_cheat_used_flag_0x00643570_is_one_way() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, SET_CHEAT_USED_FLAG, &[]);
        crate::test_support::call(&mut w, hero, SET_CHEAT_USED_FLAG, &[]);
        assert!(w.interface.cheat_used);
    }

    /// `SETCHEATUSEDFLAG` 0x00665890 answers 0 on both paths (`XOR EAX, EAX` at 0x006658A4): the command never fails, and the
    /// instruction after it runs, a second call included.
    #[test]
    fn set_cheat_used_flag_0x00665890_always_succeeds_and_the_script_goes_on() {
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let (mut w, _) = crate::test_support::world();
        let set = || Op::Action {
            command: SET_CHEAT_USED_FLAG,
            args: 0,
        };
        let ops = vec![set(), set(), Op::Const(I(9)), Op::Retn];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_ok());
        assert_eq!(machine.stack().to_vec(), [I(9)]);
        assert!(w.interface.cheat_used);
    }

    /// A Classes table (3) and talk table for ShowSpecUnlockedNotification: row 5 has NameStrRef 42 ("Templar") and
    /// Icon "ico_spec"; row 6 an Icon and no NameStrRef; row 7 a NameStrRef (43) the talk table lacks and no Icon.
    struct Classes;

    impl crate::world::game::Data for Classes {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (super::CLASSES, "NameStrRef", 5) => Some(42),
                (super::CLASSES, "NameStrRef", 7) => Some(43),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == super::CLASSES && column == "Icon" && matches!(row, 5 | 6)).then(|| "ico_spec".to_owned())
        }
        fn string(&self, id: i32) -> Option<String> {
            (id == 42).then(|| "Templar".to_owned())
        }
    }

    /// ShowSpecUnlockedNotification run once per class, over `Classes`: the alert requests it leaves.
    fn show_spec_unlocked(classes: &[i32]) -> Vec<crate::gui::AlertRequest> {
        use crate::scripting::commands::SHOW_SPEC_UNLOCKED_NOTIFICATION;
        use crate::{
            scripting::{
                functions::Functions,
                machine::{Machine, Op, Script},
            },
            world::World,
        };
        use std::sync::Arc;
        let mut w = World::default();
        let mut ops = Vec::new();
        for &class in classes {
            ops.push(Op::Const(I(class)));
            ops.push(Op::Action {
                command: SHOW_SPEC_UNLOCKED_NOTIFICATION,
                args: 1,
            });
        }
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut w);
        functions.data = Some(&Classes);
        machine.run(&script, &mut functions).unwrap();
        w.interface.alert_requests.clone()
    }

    fn spec_alert(text: &str, icon: &str) -> crate::gui::AlertRequest {
        crate::gui::AlertRequest::UberNotification {
            kind: crate::gui::panels::approval::ALERT_SPEC_UNLOCKED,
            text: text.to_owned(),
            icon: icon.to_owned(),
        }
    }

    /// Each call raises exactly one alert of type 11 (`PUSH 0xb` at 0x00628E74), in call order, with no mode test.
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_raises_one_type_11_alert_per_call() {
        let got = show_spec_unlocked(&[5, 5]);
        assert_eq!(
            got,
            [spec_alert("Templar", "ico_spec"), spec_alert("Templar", "ico_spec")]
        );
    }

    /// The text is the talk table's text of the Classes row's NameStrRef (getter +0x28 at 0x00628EE2, LocString 0x00628EF1).
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_text_is_the_rows_name_strref_text() {
        let got = show_spec_unlocked(&[5]);
        let crate::gui::AlertRequest::UberNotification { text, .. } = &got[0] else {
            panic!("{got:?}")
        };
        assert_eq!(text, "Templar");
    }

    /// The icon is the same row's Icon string (getter +0x20 at 0x00628F3B).
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_icon_is_the_rows_icon() {
        let got = show_spec_unlocked(&[5]);
        let crate::gui::AlertRequest::UberNotification { icon, .. } = &got[0] else {
            panic!("{got:?}")
        };
        assert_eq!(icon, "ico_spec");
    }

    /// ShowAreaUnlockedNotification run once in a world of the mode, its two strings pushed as a script does (the image
    /// first, the name on top): the alert requests it leaves.
    fn show_area_unlocked(mode: crate::gui::GameMode, name: &str, image: &str) -> Vec<crate::gui::AlertRequest> {
        use crate::scripting::commands::SHOW_AREA_UNLOCKED_NOTIFICATION;
        use crate::{
            scripting::{
                functions::Functions,
                machine::{Machine, Op, Script},
            },
            world::World,
        };
        use std::sync::Arc;
        let mut w = World::default();
        w.interface.game_mode = mode;
        let ops = vec![
            Op::Const(Value::String(image.into())),
            Op::Const(Value::String(name.into())),
            Op::Action {
                command: SHOW_AREA_UNLOCKED_NOTIFICATION,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut w);
        machine.run(&script, &mut functions).unwrap();
        w.interface.alert_requests.clone()
    }

    /// `SHOWAREAUNLOCKEDNOTIFICATION` 0x00663BD0 pops the area name first and the image second, and
    /// `ForScript_ShowAreaUnlockedNotification` 0x00629360 makes the first CustomText (0x006293C8) and the second
    /// CustomIcon (0x006293DE), both as given, with no lookup.
    #[test]
    fn show_area_unlocked_notification_0x00629360_name_is_the_text_and_image_the_icon() {
        let got = show_area_unlocked(crate::gui::GameMode::Explore, "Orzammar", "img");
        assert_eq!(
            got,
            [crate::gui::AlertRequest::UberNotification {
                kind: crate::gui::panels::approval::ALERT_AREA_UNLOCKED,
                text: "Orzammar".to_owned(),
                icon: "img".to_owned(),
            }]
        );
    }

    /// 0x00629360 tests no mode: the alert is raised in the loading mode too.
    #[test]
    fn show_area_unlocked_notification_0x00629360_has_no_mode_test() {
        let got = show_area_unlocked(crate::gui::GameMode::Loading, "", "");
        assert_eq!(
            got,
            [crate::gui::AlertRequest::UberNotification {
                kind: crate::gui::panels::approval::ALERT_AREA_UNLOCKED,
                text: String::new(),
                icon: String::new(),
            }]
        );
    }

    /// A row the table lacks: both getters fail (`JZ` at 0x00628EE6), both strings stay empty and the alert is still raised.
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_row_missing_leaves_both_empty() {
        assert_eq!(show_spec_unlocked(&[99]), [spec_alert("", "")]);
    }

    /// A NameStrRef the talk table lacks gives an empty text (GetText 0x004D1EB0, 0x004D1E49); the alert is still raised.
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_strref_not_found_gives_empty_text() {
        assert_eq!(show_spec_unlocked(&[7]), [spec_alert("", "")]);
    }

    /// The icon read (0x00628F22) follows the text read whether or not that succeeded: an Icon with no NameStrRef is kept.
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_icon_read_without_a_name() {
        assert_eq!(show_spec_unlocked(&[6]), [spec_alert("", "ico_spec")]);
    }

    /// A talk table holding the one string id 42.
    struct Talk;

    impl crate::world::game::Data for Talk {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn string(&self, id: i32) -> Option<String> {
            (id == 42).then(|| "Ostagar".to_owned())
        }
    }

    /// GetStringByStringId run over `cell`, with `data` as the tables: the run's result and the stack it leaves.
    fn get_string_by_string_id(
        data: Option<&dyn crate::world::game::Data>,
        cell: Value,
    ) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::commands::GET_STRING_BY_STRING_ID;
        use crate::{
            scripting::{
                functions::Functions,
                machine::{Machine, Op, Script},
            },
            world::World,
        };
        use std::sync::Arc;
        let mut w = World::default();
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(cell),
                Op::Action {
                    command: GET_STRING_BY_STRING_ID,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut w);
        functions.data = data;
        let result = machine.run(&script, &mut functions).map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }

    /// The id is looked up in the talk table (LocString 0x004D1C70, GetText 0x004D1EB0) and its text pushed (StackPushString at
    /// 0x006506F7); the command answers 0 and the script goes on.
    #[test]
    fn get_string_by_strid_0x00650680_pushes_the_talk_tables_text() {
        let (result, stack) = get_string_by_string_id(Some(&Talk), I(42));
        assert!(result.is_ok());
        assert_eq!(stack, [Value::String("Ostagar".into())]);
    }

    /// An id the talk table lacks (GetString fails, `JZ` at 0x004D1DBA) or no talk table at all (`JZ` at 0x004D1D9A) leaves the
    /// LocString's text empty (0x004D1E49): the empty string is pushed and the script goes on.
    #[test]
    fn get_string_by_strid_0x00650680_pushes_empty_for_an_id_not_found() {
        let (result, stack) = get_string_by_string_id(Some(&Talk), I(43));
        assert!(result.is_ok());
        assert_eq!(stack, [Value::String("".into())]);
        let (result, stack) = get_string_by_string_id(None, I(42));
        assert!(result.is_ok());
        assert_eq!(stack, [Value::String("".into())]);
    }

    /// A top cell that is no int fails StackPopInteger (`JNZ` at 0x006506C8 not taken): -639, the script fails and no string
    /// is pushed.
    #[test]
    fn get_string_by_strid_0x00650680_fails_the_script_for_a_cell_not_an_int() {
        let (result, stack) = get_string_by_string_id(Some(&Talk), Value::Float(42.0));
        assert!(result.is_err());
        assert!(!stack.iter().any(|v| matches!(v, Value::String(_))));
    }

    /// PlayCutscene run over the cells `cells` (the last on top) with one argument: the run's result and the stack it leaves.
    fn play_cutscene(cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        run_one_argument(crate::scripting::commands::PLAY_CUTSCENE, cells)
    }

    /// `command` run over the cells `cells` (the last on top) with one argument: the run's result and the stack it leaves.
    fn run_one_argument(command: u16, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        run_one_argument_in(&mut crate::world::World::default(), command, cells)
    }

    /// [`run_one_argument`] over the world `w`, with no tables.
    fn run_one_argument_in(
        w: &mut crate::world::World,
        command: u16,
        cells: &[Value],
    ) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        use std::sync::Arc;
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action { command, args: 1 });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }

    /// SetGameMode (0x0065E4E0): StackPopInteger (0x0065E4EB) failing returns -639 (0x0065E4F4) before any mode is asked for.
    #[test]
    fn set_game_mode_0x0065e4e0_fails_the_script_without_an_int() {
        use super::GameMode;
        use crate::scripting::commands::SET_GAME_MODE;
        let mut w = crate::world::World::default();
        assert!(run_one_argument_in(&mut w, SET_GAME_MODE, &[]).0.is_err());
        assert!(
            run_one_argument_in(&mut w, SET_GAME_MODE, &[Value::Float(1.0)])
                .0
                .is_err()
        );
        assert!(
            run_one_argument_in(&mut w, SET_GAME_MODE, &[Value::String("1".into())])
                .0
                .is_err()
        );
        assert!(!w.interface.base_pending);
        assert!(w.interface.mode_requests.is_empty());
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Explore);
    }

    /// `SetGameMode(mode, 0, 0)` (CALL 0x006414A0 at 0x0065E511): filed unforced, with no data, and nothing switched in the
    /// call; the controller's next update takes it.
    #[test]
    fn set_game_mode_0x0065e4e0_files_the_mode_unforced() {
        use super::GameMode;
        use crate::scripting::commands::SET_GAME_MODE;
        let mut w = crate::world::World::default();
        assert!(
            run_one_argument_in(&mut w, SET_GAME_MODE, &[I(GameMode::Combat as i32)])
                .0
                .is_ok()
        );
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert_eq!(
            (w.interface.base_mode, w.interface.base_force, w.interface.base_pending),
            (GameMode::Combat, false, true)
        );
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Combat);

        let mut w = crate::world::World::default();
        assert!(
            run_one_argument_in(&mut w, SET_GAME_MODE, &[I(GameMode::PartyPicker as i32)])
                .0
                .is_ok()
        );
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        let request = w.interface.mode_requests.front().expect("the request filed");
        assert_eq!((request.mode, request.force), (GameMode::PartyPicker, false));
        assert!(request.cutscene.is_none() && request.conversation.is_none());
    }

    /// `XOR EAX,EAX` at 0x0065E516: 0, nothing pushed, the cell beneath the mode untouched.
    #[test]
    fn set_game_mode_0x0065e4e0_pops_the_mode_alone() {
        use super::GameMode;
        use crate::scripting::commands::SET_GAME_MODE;
        let (result, stack) = run_one_argument(SET_GAME_MODE, &[I(5), I(GameMode::Combat as i32)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// EnableWeaponTrail (0x0065E420) over the cells given (the first is the top), its result and the stack it leaves.
    fn enable_weapon_trail(w: &mut crate::world::World, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::commands::ENABLE_WEAPON_TRAIL;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        use std::sync::Arc;
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: ENABLE_WEAPON_TRAIL,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }

    /// StackPopObject (0x0065E43D) then StackPopInteger (0x0065E45C): either failing returns -639 (0x0065E446) and the script
    /// fails, the creature's flag untouched.
    #[test]
    fn enable_weapon_trail_0x0065e420_fails_the_script_when_a_pop_fails() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert!(enable_weapon_trail(&mut w, &[]).0.is_err());
        assert!(enable_weapon_trail(&mut w, &[I(1), Value::Object(hero)]).0.is_err());
        assert!(
            enable_weapon_trail(&mut w, &[Value::Object(hero), Value::Float(1.0)])
                .0
                .is_err()
        );
        assert!(!w.get(hero).unwrap().creature.weapon_trail);
    }

    /// A creature (GetCreatureById 0x0065E46F) is given `nEnable != 0` (SETNZ at 0x0065E47D) through
    /// ForScript_EnableWeaponTrail (0x0065E483): any non-zero on, 0 off.
    #[test]
    fn enable_weapon_trail_0x0065e420_gives_a_creature_the_flag_as_a_bool() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert!(enable_weapon_trail(&mut w, &[Value::Object(hero), I(7)]).0.is_ok());
        assert!(w.get(hero).unwrap().creature.weapon_trail);
        assert!(enable_weapon_trail(&mut w, &[Value::Object(hero), I(0)]).0.is_ok());
        assert!(!w.get(hero).unwrap().creature.weapon_trail);
        assert!(enable_weapon_trail(&mut w, &[Value::Object(hero), I(-1)]).0.is_ok());
        assert!(w.get(hero).unwrap().creature.weapon_trail);
    }

    /// An id that is no creature skips the call (JZ at 0x0065E476) and still answers 0 (0x0065E488): the script goes on.
    #[test]
    fn enable_weapon_trail_0x0065e420_does_nothing_for_no_creature() {
        use crate::math::Vec3;
        let (mut w, area) = crate::test_support::world();
        let placeable = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::ZERO,
        );
        let (result, _) = enable_weapon_trail(&mut w, &[Value::Object(placeable), I(1)]);
        assert!(result.is_ok());
        assert!(!w.get(placeable).unwrap().creature.weapon_trail);
        assert!(
            enable_weapon_trail(&mut w, &[Value::Object(crate::scripting::value::OBJECT_INVALID), I(1)])
                .0
                .is_ok()
        );
    }

    /// The two arguments popped and nothing pushed: the cell beneath them stays.
    #[test]
    fn enable_weapon_trail_0x0065e420_pops_its_two_arguments_alone() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let (result, stack) = enable_weapon_trail(&mut w, &[Value::Object(hero), I(1), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// PlayOrStopMusic (0x0065CFD0), PlayMusic's and StopMusic's handler: the name popped as a string (0x0065D01A), 0 answered
    /// (0x0065D051) and nothing pushed; the script goes on to the command after it.
    #[test]
    fn play_or_stop_music_0x0065cfd0_pops_the_name_and_goes_on() {
        use crate::scripting::commands::{PLAY_MUSIC, SHOW_TUTORIAL, STOP_MUSIC};
        use crate::{
            scripting::{
                functions::Functions,
                machine::{Machine, Op, Script},
            },
            world::World,
        };
        use std::sync::Arc;
        for command in [PLAY_MUSIC, STOP_MUSIC] {
            let mut w = World::default();
            let ops = vec![
                Op::Const(Value::String("mus_a".into())),
                Op::Action { command, args: 1 },
                Op::Const(I(9)),
                Op::Action {
                    command: SHOW_TUTORIAL,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            let mut f = Functions::new(&mut w);
            assert!(machine.run(&script, &mut f).is_ok());
            assert!(
                f.log.iter().any(|l| l == "tutorial: 9"),
                "the script ran past the music command"
            );
            assert_eq!(machine.stack(), []);
        }
    }

    /// StackPopString (0x00A2F4C0) asks for a string's tag 5 (0x00A2F4E7): an int, a float, an object or a resource (tag
    /// 0x60) on top fails the pop, and the command returns -639 (0x0065D034), failing the script.
    #[test]
    fn play_or_stop_music_0x0065cfd0_fails_the_script_without_a_string() {
        use crate::scripting::commands::{PLAY_MUSIC, STOP_MUSIC};
        for command in [PLAY_MUSIC, STOP_MUSIC] {
            assert!(run_one_argument(command, &[I(3)]).0.is_err());
            assert!(run_one_argument(command, &[Value::Float(1.0)]).0.is_err());
            assert!(run_one_argument(command, &[Value::Object(7)]).0.is_err());
            assert!(run_one_argument(command, &[Value::Resource("mus_a".into())]).0.is_err());
            // A string beneath the top cell is not looked for: only the top is asked.
            assert!(
                run_one_argument(command, &[Value::String("mus_a".into()), I(3)])
                    .0
                    .is_err()
            );
        }
    }

    /// StackPopString (0x00A2F4C0) answers 0 for a stack with no cell (the JG at 0x00A2F4D5 not taken), and the command
    /// returns -639 (0x0065D034), failing the script.
    #[test]
    fn play_or_stop_music_0x0065cfd0_fails_the_script_on_an_empty_stack() {
        use crate::scripting::commands::{PLAY_MUSIC, STOP_MUSIC};
        for command in [PLAY_MUSIC, STOP_MUSIC] {
            assert!(run_one_argument(command, &[]).0.is_err());
        }
    }

    /// After the pop only SoundManager::Get (0x0065D03B), its answer unused: no sound is asked of the host, nothing is
    /// printed, and the end-credits music flag stays as it was.
    #[test]
    fn play_or_stop_music_0x0065cfd0_asks_for_no_sound() {
        use crate::scripting::commands::{PLAY_MUSIC, STOP_MUSIC};
        use crate::{
            scripting::{
                functions::Functions,
                machine::{Machine, Op, Script},
            },
            world::World,
        };
        use std::sync::Arc;
        for command in [PLAY_MUSIC, STOP_MUSIC] {
            let mut w = World::default();
            let ops = vec![
                Op::Const(Value::String("mus_a".into())),
                Op::Action { command, args: 1 },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            {
                let mut f = Functions::new(&mut w);
                assert!(machine.run(&script, &mut f).is_ok());
                assert!(f.log.is_empty());
            }
            assert!(w.interface.sounds.is_empty());
            assert!(!w.interface.end_credits_music);
        }
    }

    /// One cell popped, the name: the cell beneath it stays.
    #[test]
    fn play_or_stop_music_0x0065cfd0_pops_the_name_alone() {
        use crate::scripting::commands::{PLAY_MUSIC, STOP_MUSIC};
        for command in [PLAY_MUSIC, STOP_MUSIC] {
            let (result, stack) = run_one_argument(command, &[I(5), Value::String("mus_a".into())]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(5)]);
        }
    }

    /// `StackPopObject` (CALL 0x00A2F6D0 at 0x00651253) takes the one object off the top; the cell beneath it stays.
    #[test]
    fn play_cutscene_0x00651240_pops_its_one_object_only() {
        let (result, stack) = play_cutscene(&[I(5), Value::Object(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// The popped object is never used (only EAX, the pop's result, is read from 0x00651258): no cutscene, no GUI, nothing
    /// pushed, the interface as it was.
    #[test]
    fn play_cutscene_0x00651240_changes_nothing() {
        use crate::scripting::commands::PLAY_CUTSCENE;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let before = format!("{:?}", w.interface);
        assert_eq!(
            crate::test_support::call(&mut w, hero, PLAY_CUTSCENE, &[Value::Object(hero)]),
            []
        );
        assert_eq!(format!("{:?}", w.interface), before);
    }

    /// A failed pop (EAX 0) gives `NEG`/`SBB`/`AND`/`ADD` at 0x00651258-0x00651261 the value -0x27F (-639), so the script
    /// fails; a pop that succeeds gives 0 and the script goes on.
    #[test]
    fn play_cutscene_0x00651240_fails_the_script_on_an_empty_stack() {
        let (result, _) = play_cutscene(&[]);
        assert!(result.is_err());
        let (result, stack) = play_cutscene(&[Value::Object(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, []);
    }

    /// `StackPopInteger` (CALL 0x00A2F3C0 at 0x00651793) takes the one int off the top; the cell beneath it stays.
    #[test]
    fn show_tutorial_0x00651780_pops_its_one_int_only() {
        use crate::scripting::commands::SHOW_TUTORIAL;
        let (result, stack) = run_one_argument(SHOW_TUTORIAL, &[I(5), I(3)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// The popped int is never used (only EAX, the pop's result, is read from 0x00651798): no tutorial shown, nothing
    /// pushed, the interface as it was.
    #[test]
    fn show_tutorial_0x00651780_changes_nothing() {
        use crate::scripting::commands::SHOW_TUTORIAL;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let before = format!("{:?}", w.interface);
        assert_eq!(crate::test_support::call(&mut w, hero, SHOW_TUTORIAL, &[I(3)]), []);
        assert_eq!(format!("{:?}", w.interface), before);
    }

    /// A failed pop (EAX 0: the stack empty, or a top cell that is no int) gives `NEG`/`SBB`/`AND`/`ADD` at
    /// 0x00651798-0x006517A1 the value -0x27F (-639), so the script fails; an int popped gives 0 and the script goes on.
    #[test]
    fn show_tutorial_0x00651780_fails_the_script_when_no_int_is_popped() {
        use crate::scripting::commands::SHOW_TUTORIAL;
        assert!(run_one_argument(SHOW_TUTORIAL, &[]).0.is_err());
        assert!(run_one_argument(SHOW_TUTORIAL, &[Value::Float(3.0)]).0.is_err());
        let (result, stack) = run_one_argument(SHOW_TUTORIAL, &[I(3)]);
        assert!(result.is_ok());
        assert_eq!(stack, []);
    }

    /// `PUSH 0x1` at 0x00651AB6 into StackPushInteger (0x00651AB8): the answer is 1, PLATFORM_PC, whatever the world.
    #[test]
    fn get_platform_0x00651ab0_pushes_one() {
        use crate::scripting::commands::GET_PLATFORM;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert_eq!(crate::test_support::call(&mut w, hero, GET_PLATFORM, &[]), [I(1)]);
        let mut empty = crate::world::World::default();
        assert_eq!(crate::test_support::call(&mut empty, 0, GET_PLATFORM, &[]), [I(1)]);
    }

    /// No pop is called between 0x00651AB0 and 0x00651ACB: a cell already on the stack stays under the pushed 1.
    #[test]
    fn get_platform_0x00651ab0_pops_nothing() {
        use crate::scripting::commands::GET_PLATFORM;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let left = crate::test_support::call_counted(&mut w, hero, GET_PLATFORM, &[I(5)], 0);
        assert_eq!(left, [I(5), I(1)]);
    }

    /// A push that succeeds gives `NEG`/`SBB`/`AND`/`ADD` at 0x00651ABD-0x00651AC6 the value 0: the script goes on past
    /// the call.
    #[test]
    fn get_platform_0x00651ab0_lets_the_script_go_on() {
        use crate::scripting::commands::{GET_PLATFORM, SHOW_TUTORIAL};
        use crate::{
            scripting::{
                functions::Functions,
                machine::{Machine, Op, Script},
            },
            world::World,
        };
        use std::sync::Arc;
        let mut w = World::default();
        let ops = vec![
            Op::Action {
                command: GET_PLATFORM,
                args: 0,
            },
            Op::Const(I(9)),
            Op::Action {
                command: SHOW_TUTORIAL,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_ok());
        assert_eq!(machine.stack(), [I(1)]);
    }

    /// `PUSH 0x0` at 0x00653C36 into StackPushInteger (0x00653C38), no pop before it: the answer is 0 (FALSE) on top of the
    /// cells already there, which stay as they were.
    #[test]
    fn get_debug_helpers_enabled_0x00653c30_pushes_zero_and_pops_nothing() {
        use crate::scripting::commands::GET_DEBUG_HELPERS_ENABLED;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert_eq!(
            crate::test_support::call(&mut w, hero, GET_DEBUG_HELPERS_ENABLED, &[]),
            [I(0)]
        );
        let left = crate::test_support::call_counted(&mut w, hero, GET_DEBUG_HELPERS_ENABLED, &[I(5)], 0);
        assert_eq!(left, [I(5), I(0)]);
    }

    /// The world timer's total seconds (slot +0x14 of ClientExoApp+0xD4, 0x00653C6B) through `_ftol2_sse` (0x00653C6D), which
    /// truncates: 12.9 s answers 12, under a second 0.
    #[test]
    fn get_time_0x00653c50_pushes_the_timers_whole_seconds() {
        use crate::scripting::commands::GET_TIME;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.tick(0.5);
        assert_eq!(crate::test_support::call(&mut w, hero, GET_TIME, &[]), [I(0)]);
        w.tick(12.9);
        assert_eq!(crate::test_support::call(&mut w, hero, GET_TIME, &[]), [I(12)]);
    }

    /// No pop between 0x00653C50 and 0x00653C8C: a cell already on the stack stays under the pushed seconds.
    #[test]
    fn get_time_0x00653c50_pops_nothing() {
        use crate::scripting::commands::GET_TIME;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.tick(3.0);
        let left = crate::test_support::call_counted(&mut w, hero, GET_TIME, &[I(5)], 0);
        assert_eq!(left, [I(5), I(3)]);
    }

    /// The total moves on with the frames, and stands while the world is held (WorldTimer::Update 0x00A358F0 adds nothing
    /// with the freeze byte +0x58 set, 0x00A358F6): GetTime answers the same seconds through a cutscene, more after it.
    #[test]
    fn get_time_0x00653c50_stands_while_the_world_is_held() {
        use crate::scripting::commands::GET_TIME;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.tick(4.0);
        assert_eq!(crate::test_support::call(&mut w, hero, GET_TIME, &[]), [I(4)]);
        w.set_held(true);
        w.tick(9.0);
        assert_eq!(crate::test_support::call(&mut w, hero, GET_TIME, &[]), [I(4)]);
        w.set_held(false);
        w.tick(11.0);
        assert_eq!(crate::test_support::call(&mut w, hero, GET_TIME, &[]), [I(6)]);
    }

    /// The one handler (0x00651BE0) for UnlockAchievement and UnlockAchievementByID: a pop that fails (StackPopString at
    /// 0x00651C35 for a cell that is no string, a resource's included; StackPopInteger at 0x00651C8B for one that is no int;
    /// either on an empty stack) returns -0x27F (-639, 0x00651C4F) and the script fails, before any unlock.
    #[test]
    fn unlock_achievement_0x00651be0_fails_the_script_when_the_pop_fails() {
        use crate::scripting::commands::{UNLOCK_ACHIEVEMENT, UNLOCK_ACHIEVEMENT_BY_ID};
        let resource = Value::Resource("ACH_A".into());
        assert!(run_one_argument(UNLOCK_ACHIEVEMENT, &[]).0.is_err());
        assert!(run_one_argument(UNLOCK_ACHIEVEMENT, &[I(7)]).0.is_err());
        assert!(run_one_argument(UNLOCK_ACHIEVEMENT, &[resource]).0.is_err());
        assert!(run_one_argument(UNLOCK_ACHIEVEMENT_BY_ID, &[]).0.is_err());
        assert!(
            run_one_argument(UNLOCK_ACHIEVEMENT_BY_ID, &[Value::String("7".into())])
                .0
                .is_err()
        );
    }

    /// A pop that succeeds ends at `XOR EAX,EAX` (0x00651CC6): 0, nothing pushed, the cell beneath the argument untouched
    /// and the script going on.
    #[test]
    fn unlock_achievement_0x00651be0_takes_its_argument_alone_and_goes_on() {
        use crate::scripting::commands::{UNLOCK_ACHIEVEMENT, UNLOCK_ACHIEVEMENT_BY_ID};
        let (result, stack) = run_one_argument(UNLOCK_ACHIEVEMENT, &[I(5), Value::String("ACH_A".into())]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
        let (result, stack) = run_one_argument(UNLOCK_ACHIEVEMENT_BY_ID, &[I(5), I(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// GetHasAchievement (0x00651CF0, command 0x275) for a name whose record is not unlocked, or that no record has, pushes 0
    /// (BL left 0 from 0x00651D23, pushed at 0x00651DD7).
    #[test]
    fn get_has_achievement_0x00651cf0_answers_0_for_a_name_not_unlocked() {
        use crate::scripting::commands::GET_HAS_ACHIEVEMENT;
        let mut w = crate::world::World::default();
        w.interface.unlock_achievement(7, "ACH_A".to_owned());
        let (result, stack) = run_one_argument_in(&mut w, GET_HAS_ACHIEVEMENT, &[Value::String("ACH_B".into())]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(0)]);
        let (_, stack) = run_one_argument_in(&mut w, GET_HAS_ACHIEVEMENT, &[Value::String("ACH_A".into())]);
        assert_eq!(stack, [I(1)]);
    }

    /// GetHasAchievementByID (command 0x25B) pushes the record's unlocked byte (+0x10C, `HasAchievementByIndex` 0x0047A5C0 at
    /// 0x00651DC2) as 1 or 0.
    #[test]
    fn get_has_achievement_0x00651cf0_by_id_answers_the_records_unlocked_byte() {
        use crate::scripting::commands::GET_HAS_ACHIEVEMENT_BY_ID;
        let mut w = crate::world::World::default();
        assert_eq!(
            run_one_argument_in(&mut w, GET_HAS_ACHIEVEMENT_BY_ID, &[I(7)]).1,
            [I(0)]
        );
        w.interface.unlock_achievement(7, "ACH_A".to_owned());
        assert_eq!(
            run_one_argument_in(&mut w, GET_HAS_ACHIEVEMENT_BY_ID, &[I(7)]).1,
            [I(1)]
        );
        assert_eq!(
            run_one_argument_in(&mut w, GET_HAS_ACHIEVEMENT_BY_ID, &[I(8)]).1,
            [I(0)]
        );
    }

    /// An id with no record, negative or past the records (compared unsigned, `JNC` at 0x0047A5F0), pushes 0.
    #[test]
    fn get_has_achievement_0x00651cf0_by_id_answers_0_for_an_id_without_a_record() {
        use crate::scripting::commands::GET_HAS_ACHIEVEMENT_BY_ID;
        let mut w = crate::world::World::default();
        w.interface.unlock_achievement(7, "ACH_A".to_owned());
        for id in [-1, i32::MIN, 400, i32::MAX] {
            let (result, stack) = run_one_argument_in(&mut w, GET_HAS_ACHIEVEMENT_BY_ID, &[I(id)]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(0)], "id {id}");
        }
    }

    /// A pop that fails (StackPopString at 0x00651D44 for a cell that is no string, a resource's included; StackPopInteger at
    /// 0x00651D9D for one that is no int; either on an empty stack) returns -0x27F (-639, 0x00651D5E): the script fails and
    /// no answer is pushed.
    #[test]
    fn get_has_achievement_0x00651cf0_fails_the_script_when_the_pop_fails() {
        use crate::scripting::commands::{GET_HAS_ACHIEVEMENT, GET_HAS_ACHIEVEMENT_BY_ID};
        for (command, cells) in [
            (GET_HAS_ACHIEVEMENT, vec![]),
            (GET_HAS_ACHIEVEMENT, vec![I(7)]),
            (GET_HAS_ACHIEVEMENT, vec![Value::Resource("ACH_A".into())]),
            (GET_HAS_ACHIEVEMENT_BY_ID, vec![]),
            (GET_HAS_ACHIEVEMENT_BY_ID, vec![Value::String("7".into())]),
        ] {
            let (result, stack) = run_one_argument(command, &cells);
            assert!(result.is_err(), "{command} over {cells:?}");
            assert!(
                !stack.contains(&I(0)) && !stack.contains(&I(1)),
                "{command} over {cells:?}"
            );
        }
    }

    /// A pop that succeeds pushes one int (0x00651DD7) over the cells beneath the argument, which stay, and returns 0
    /// (0x00651DFD): the script goes on.
    #[test]
    fn get_has_achievement_0x00651cf0_pushes_one_int_over_the_stack_beneath() {
        use crate::scripting::commands::{GET_HAS_ACHIEVEMENT, GET_HAS_ACHIEVEMENT_BY_ID};
        let (result, stack) = run_one_argument(GET_HAS_ACHIEVEMENT, &[I(5), Value::String("ACH_A".into())]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
        let (result, stack) = run_one_argument(GET_HAS_ACHIEVEMENT_BY_ID, &[I(5), I(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// `command` run with no arguments over the cells `cells` (the last on top) in the world `w`: the run's result and
    /// the stack it leaves.
    fn run_no_arguments_in(
        w: &mut crate::world::World,
        command: u16,
        cells: &[Value],
    ) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        use std::sync::Arc;
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action { command, args: 0 });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }

    /// GetAutoPauseCombatStatus (0x0065E520): ClientOptions +0xB8 read (CALL 0x00838210 at 0x0065E52C), zero-extended
    /// (0x0065E537) and pushed as an int (CALL 0x00A2D650 at 0x0065E53B); nothing popped, the cell beneath untouched.
    #[test]
    fn get_auto_pause_combat_status_0x0065e520_pushes_the_option() {
        use crate::scripting::commands::GET_AUTO_PAUSE_COMBAT_STATUS;
        let mut w = crate::world::World::default();
        w.interface.auto_pause_combat = true;
        let (result, stack) = run_no_arguments_in(&mut w, GET_AUTO_PAUSE_COMBAT_STATUS, &[I(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(7), I(1)]);

        let mut w = crate::world::World::default();
        w.interface.auto_pause_combat = false;
        let (result, stack) = run_no_arguments_in(&mut w, GET_AUTO_PAUSE_COMBAT_STATUS, &[I(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(7), I(0)]);
    }

    /// PlayMovie (0x0065ECB0): the popped name passed as given to ForScript_PlayMovie (CALL 0x006DC680 at 0x0065ED44),
    /// which queues a non-empty name (0x006DC6B3) and files mode 10 unforced (0x006DC6D0), not switched in the call.
    #[test]
    fn play_movie_0x0065ecb0_queues_the_name_and_files_the_movie_mode() {
        use super::GameMode;
        use crate::scripting::commands::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        let before = w.interface.game_mode;
        let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource("Intro.bik".into())]);
        assert!(result.is_ok());
        assert_eq!(w.interface.movies, ["Intro.bik"]);
        assert_eq!(w.interface.game_mode, before);
        assert!(w.interface.mode_request_waiting());
        assert!(w.interface.movie.active);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Movie);
    }

    /// An empty name queues nothing (`JBE` at 0x006DC6B7) but still files mode 10 (0x006DC6D0).
    #[test]
    fn play_movie_0x0065ecb0_files_the_mode_for_an_empty_name() {
        use super::GameMode;
        use crate::scripting::commands::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource("".into())]);
        assert!(result.is_ok());
        assert!(w.interface.movies.is_empty());
        assert!(w.interface.mode_request_waiting());
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Movie);
    }

    /// `GameModeMovie::QueueMovie` (0x006DC660): each name is appended behind the ones before (push_back, 0x006DC674), exactly
    /// as given, so movies a script queues one after another keep its order.
    #[test]
    fn queue_movie_0x006dc660_appends_each_name_as_given_in_order() {
        use crate::scripting::commands::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        for name in ["Intro.bik", "second", "Third.BIK"] {
            let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource(name.into())]);
            assert!(result.is_ok());
        }
        assert_eq!(w.interface.movies, ["Intro.bik", "second", "Third.BIK"]);
    }

    /// `GameModeMovie::QueueMovie` (0x006DC660): an empty name (length +0x14 of 0, `JBE` at 0x006DC668) is dropped, the list
    /// already queued left as it was, and a later name still goes behind it.
    #[test]
    fn queue_movie_0x006dc660_an_empty_name_leaves_the_list_as_it_was() {
        use crate::scripting::commands::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        for name in ["a", "", "b"] {
            let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource(name.into())]);
            assert!(result.is_ok());
        }
        assert_eq!(w.interface.movies, ["a", "b"]);
    }

    /// `ForScript_PlayMovie` (0x006DC680): each call plays `audio_categories/ducking/OnMovie` once, with no object and no
    /// place (`ForScript_PlaySound(path, 0, 0, 0)`, the CALL at 0x006DC6FD), an empty name's call too; a pop that fails
    /// (0x0065ED02) ends PlayMovie before ForScript_PlayMovie, so no event is played.
    #[test]
    fn play_movie_0x006dc680_plays_the_on_movie_event_once_per_call() {
        use crate::gui::sound::SoundRequest;
        use crate::scripting::commands::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        w.interface.sounds.clear();
        for name in ["Intro.bik", ""] {
            let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource(name.into())]);
            assert!(result.is_ok());
        }
        assert_eq!(
            w.interface.sounds,
            [
                SoundRequest::Engine(crate::audio::ON_MOVIE),
                SoundRequest::Engine(crate::audio::ON_MOVIE)
            ]
        );
        let mut w = crate::world::World::default();
        w.interface.sounds.clear();
        let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[I(1)]);
        assert!(result.is_err());
        assert!(w.interface.sounds.is_empty(), "no event without the call");
    }

    /// `ForScript_PlayMovie` (0x006DC680): the not-finished byte (+0x84) is set (0x006DC713), so the movie mode, once taken, is
    /// not finished until its `Finish` clears the byte.
    #[test]
    fn play_movie_0x006dc680_sets_the_not_finished_byte() {
        use super::GameMode;
        use crate::scripting::commands::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        assert!(!w.interface.movie.active, "fixture: no movie asked for");
        let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource("Intro.bik".into())]);
        assert!(result.is_ok());
        assert!(w.interface.movie.active);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Movie);
        assert!(w.interface.movie.active, "still playing: only Finish clears it");
        w.interface.movie.finish();
        assert!(!w.interface.movie.active);
    }

    /// `ForScript_PlayMovie` (0x006DC680): past the name's queueing (0x006DC6BA) the mode is asked for (0x006DC6D0), then
    /// the event played (0x006DC6FD), then the byte set (0x006DC713), one after the other in the one call: the request
    /// made for a caller with no name of its own (`PlayStartupMovies`, the CALL at 0x006DC835) does all three, queues no
    /// name, and its event goes behind the sounds already asked for.
    #[test]
    fn play_movie_0x006dc680_files_the_mode_then_plays_the_event_then_sets_the_byte() {
        use super::GameMode;
        use crate::gui::sound::SoundRequest;
        let mut w = crate::world::World::default();
        let earlier = SoundRequest::Stop {
            event: "earlier".into(),
        };
        w.interface.sounds = vec![earlier.clone()];
        let before = w.interface.game_mode;
        w.interface.play_movie();
        assert!(w.interface.movies.is_empty());
        assert!(w.interface.mode_request_waiting());
        assert_eq!(w.interface.game_mode, before, "filed, not switched");
        assert_eq!(
            w.interface.sounds,
            [earlier, SoundRequest::Engine(crate::audio::ON_MOVIE)]
        );
        assert!(w.interface.movie.active);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Movie);
    }

    /// `XOR EAX,EAX` at 0x0065ED68: 0, nothing pushed, the cell beneath the name untouched.
    #[test]
    fn play_movie_0x0065ecb0_pops_the_name_alone() {
        use crate::scripting::commands::PLAY_MOVIE;
        let (result, stack) = run_one_argument(PLAY_MOVIE, &[I(5), Value::Resource("intro".into())]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// `command` run with `args` arguments over the cells `cells` (the last on top) in the world `w`: the run's result and
    /// the stack it leaves.
    fn run_in(
        w: &mut crate::world::World,
        command: u16,
        args: u8,
        cells: &[Value],
    ) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        use std::sync::Arc;
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action { command, args });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }

    /// A world whose hero (the controlled creature) stands in an area, and a waypoint there with a map note (+0x440) and
    /// MapNoteEnabled (+0x444) as given.
    fn pin_world(enabled: i32) -> (crate::world::World, u32) {
        use crate::math::Vec3;
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        let pin = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        let o = w.get_mut(pin).unwrap();
        o.state.insert("has_map_note", 1);
        o.state.insert("map_note_enabled", enabled);
        (w, pin)
    }

    /// SetMapPinState (0x0065ED90): StackPopObject (0x0065EDA6), then StackPopInteger (0x0065EDC4); either failing returns
    /// -639 (0x0065EDAF) with the waypoint untouched.
    #[test]
    fn set_map_pin_state_0x0065ed90_fails_the_script_on_a_bad_pop() {
        use crate::scripting::commands::SET_MAP_PIN_STATE;
        let (mut w, pin) = pin_world(0);
        for cells in [
            vec![],
            vec![I(1)],
            vec![I(1), I(1)],
            vec![Value::Object(pin)],
            vec![Value::Float(1.0), Value::Object(pin)],
            vec![Value::String("1".into()), Value::Object(pin)],
        ] {
            assert!(run_in(&mut w, SET_MAP_PIN_STATE, 2, &cells).0.is_err());
            assert_eq!(w.get(pin).unwrap().state.get("map_note_enabled"), Some(&0));
        }
    }

    /// `SETNZ CL` at 0x0065EDE6 into +0x444 (0x007C4934): any non-zero as 1, 0 as 0, so the note turns off as well as on.
    #[test]
    fn set_map_pin_state_0x0065ed90_stores_the_flag_as_a_bool() {
        use crate::scripting::commands::{GET_MAP_PIN_STATE, SET_MAP_PIN_STATE};
        let (mut w, pin) = pin_world(0);
        for (flag, stored) in [(5, 1), (0, 0), (-1, 1), (1, 1), (0, 0)] {
            assert!(
                run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(flag), Value::Object(pin)])
                    .0
                    .is_ok()
            );
            assert_eq!(w.get(pin).unwrap().state.get("map_note_enabled"), Some(&stored));
            assert_eq!(
                run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(pin)]).1,
                [I(stored)]
            );
        }
    }

    /// `UpdateMapNoteList` (CALL 0x007C4370 at 0x007C493A): a noted waypoint in the controlled area joins the list as it is
    /// enabled and leaves it as it is disabled.
    #[test]
    fn set_map_pin_state_0x0065ed90_updates_the_map_note_list() {
        use crate::gui::panels::map::update_map_note_list;
        use crate::scripting::commands::SET_MAP_PIN_STATE;
        let (mut w, pin) = pin_world(0);
        assert!(!update_map_note_list(&w, pin));
        run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(1), Value::Object(pin)])
            .0
            .unwrap();
        assert!(update_map_note_list(&w, pin));
        run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(0), Value::Object(pin)])
            .0
            .unwrap();
        assert!(!update_map_note_list(&w, pin));
    }

    /// `ForScript_SetMapPinState` (0x007C4930) writes the flag alone; `UpdateMapNoteList` (0x007C4370) still asks for a map
    /// note (+0x440) and the controlled creature's area, so an enabled pin without a note or elsewhere is not listed.
    #[test]
    fn for_script_set_map_pin_state_0x007c4930_lists_only_what_update_map_note_list_admits() {
        use crate::gui::panels::map::update_map_note_list;
        use crate::math::Vec3;
        use crate::scripting::commands::SET_MAP_PIN_STATE;
        use crate::world::state::object::ObjectType;
        let (mut w, noteless) = pin_world(0);
        w.get_mut(noteless).unwrap().state.insert("has_map_note", 0);
        let elsewhere_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let elsewhere = w.add(ObjectType::Waypoint, "wp2", "wp2", elsewhere_area, Vec3::ZERO);
        w.get_mut(elsewhere).unwrap().state.insert("has_map_note", 1);
        for pin in [noteless, elsewhere] {
            run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(1), Value::Object(pin)])
                .0
                .unwrap();
            assert_eq!(w.get(pin).unwrap().state.get("map_note_enabled"), Some(&1));
            assert!(!update_map_note_list(&w, pin));
        }
    }

    /// GetWayPointById (0x005D5C60) null, `JZ` at 0x0065EDDF to the `XOR EAX,EAX` at 0x0065EDF1: anything not a waypoint,
    /// or no object, is untouched and the command answers 0.
    #[test]
    fn set_map_pin_state_0x0065ed90_leaves_anything_not_a_waypoint() {
        use crate::math::Vec3;
        use crate::scripting::commands::SET_MAP_PIN_STATE;
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        for o in [c, p, crate::scripting::value::OBJECT_INVALID] {
            assert!(
                run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(1), Value::Object(o)])
                    .0
                    .is_ok()
            );
        }
        for o in [c, p] {
            assert!(!w.get(o).unwrap().state.contains_key("map_note_enabled"));
        }
    }

    /// `XOR EAX,EAX` at 0x0065EDF1: 0, nothing pushed, the cell beneath the two arguments untouched.
    #[test]
    fn set_map_pin_state_0x0065ed90_pops_its_two_arguments_alone() {
        use crate::scripting::commands::SET_MAP_PIN_STATE;
        let (mut w, pin) = pin_world(0);
        let (result, stack) = run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(9), I(1), Value::Object(pin)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(9)]);
    }

    /// GetMapPinState (0x0065EE00): StackPopObject (0x0065EE10) failing returns -639 (0x0065EE19), nothing pushed.
    #[test]
    fn get_map_pin_state_0x0065ee00_fails_the_script_without_an_object() {
        use crate::scripting::commands::GET_MAP_PIN_STATE;
        let (mut w, _) = pin_world(1);
        for cells in [vec![], vec![I(1)], vec![Value::String("wp".into())]] {
            let (result, stack) = run_in(&mut w, GET_MAP_PIN_STATE, 1, &cells);
            assert!(result.is_err());
            assert!(stack.len() <= cells.len(), "nothing pushed");
        }
    }

    /// `MOV ESI, [EAX + 0x444]` at 0x0065EE37: the waypoint's MapNoteEnabled as it holds it, as loaded and as SetMapPinState
    /// (0x0065ED90) leaves it.
    #[test]
    fn get_map_pin_state_0x0065ee00_reads_the_waypoints_map_note_enabled() {
        use crate::scripting::commands::{GET_MAP_PIN_STATE, SET_MAP_PIN_STATE};
        let (mut w, pin) = pin_world(1);
        assert_eq!(run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(pin)]).1, [I(1)]);
        let (mut w, pin) = pin_world(0);
        assert_eq!(run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(pin)]).1, [I(0)]);
        run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(7), Value::Object(pin)])
            .0
            .unwrap();
        assert_eq!(run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(pin)]).1, [I(1)]);
        run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(0), Value::Object(pin)])
            .0
            .unwrap();
        assert_eq!(run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(pin)]).1, [I(0)]);
    }

    /// `OR ESI,-1` at 0x0065EE0D, kept by the `JZ` at 0x0065EE35: -1 for anything not a waypoint, or no object.
    #[test]
    fn get_map_pin_state_0x0065ee00_answers_minus_one_for_anything_not_a_waypoint() {
        use crate::math::Vec3;
        use crate::scripting::commands::GET_MAP_PIN_STATE;
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("map_note_enabled", 1);
        for o in [c, p, crate::scripting::value::OBJECT_INVALID] {
            let (result, stack) = run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(o)]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(-1)]);
        }
    }

    /// The object alone popped and the one int pushed (0x0065EE44); the waypoint's state untouched.
    #[test]
    fn get_map_pin_state_0x0065ee00_pops_the_object_alone_and_changes_nothing() {
        use crate::scripting::commands::GET_MAP_PIN_STATE;
        let (mut w, pin) = pin_world(1);
        let before = w.get(pin).unwrap().state.clone();
        let (result, stack) = run_in(&mut w, GET_MAP_PIN_STATE, 1, &[I(9), Value::Object(pin)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(9), I(1)]);
        assert_eq!(w.get(pin).unwrap().state, before);
    }

    /// LinkAreaMiniMaps (0x0065F7C0): StackPopString (0x0065F817, 0x0065F84F) failing returns -639 (0x0065F83E): no pair
    /// linked, nothing pushed.
    #[test]
    fn link_area_mini_maps_0x0065f7c0_fails_the_script_on_a_bad_pop() {
        use crate::scripting::commands::LINK_AREA_MINI_MAPS;
        let s = |t: &str| Value::String(t.into());
        for cells in [
            vec![],
            vec![s("a")],
            vec![I(1), s("a")],
            vec![s("b"), I(1)],
            vec![Value::Resource("b".into()), s("a")],
        ] {
            let mut w = crate::world::World::default();
            assert!(run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells).0.is_err());
            assert!(w.interface.minimap_links.is_empty());
        }
    }

    /// The first string popped is the first area (the pushes at 0x0065F868 and 0x0065F86D), kept as given and appended
    /// again on a repeat (0x00602B24, 0x00602B38).
    #[test]
    fn link_area_mini_maps_0x0065f7c0_appends_the_pair_in_the_order_popped() {
        use crate::scripting::commands::LINK_AREA_MINI_MAPS;
        let mut w = crate::world::World::default();
        let cells = [Value::String("lot101AR".into()), Value::String("Lot100ar".into())];
        run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells).0.unwrap();
        run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells).0.unwrap();
        let pair = ("Lot100ar".to_owned(), "lot101AR".to_owned());
        assert_eq!(w.interface.minimap_links, [pair.clone(), pair]);
    }

    /// `MOV AL,1` at 0x00602B4E, pushed at 0x0065F884: TRUE on every success, a repeat included.
    #[test]
    fn link_area_mini_maps_0x0065f7c0_answers_true() {
        use crate::scripting::commands::LINK_AREA_MINI_MAPS;
        let mut w = crate::world::World::default();
        let cells = [Value::String("b".into()), Value::String("a".into())];
        assert_eq!(run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells).1, [I(1)]);
        assert_eq!(run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells).1, [I(1)]);
    }

    /// The two strings alone popped, the one int pushed above the cell beneath.
    #[test]
    fn link_area_mini_maps_0x0065f7c0_pops_its_two_strings_alone() {
        use crate::scripting::commands::LINK_AREA_MINI_MAPS;
        let mut w = crate::world::World::default();
        let cells = [I(9), Value::String("b".into()), Value::String("a".into())];
        let (result, stack) = run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells);
        assert!(result.is_ok());
        assert_eq!(stack, [I(9), I(1)]);
    }

    /// The option is read afresh at each call (0x0065E52C): a change between two calls shows in the second.
    #[test]
    fn get_auto_pause_combat_status_0x0065e520_follows_the_option() {
        use crate::scripting::commands::GET_AUTO_PAUSE_COMBAT_STATUS;
        let mut w = crate::world::World::default();
        w.interface.auto_pause_combat = false;
        assert_eq!(run_no_arguments_in(&mut w, GET_AUTO_PAUSE_COMBAT_STATUS, &[]).1, [I(0)]);
        w.interface.auto_pause_combat = true;
        assert_eq!(run_no_arguments_in(&mut w, GET_AUTO_PAUSE_COMBAT_STATUS, &[]).1, [I(1)]);
        w.interface.auto_pause_combat = false;
        assert_eq!(run_no_arguments_in(&mut w, GET_AUTO_PAUSE_COMBAT_STATUS, &[]).1, [I(0)]);
    }

    /// GetShowSpecialMoveFloaties (0x00666340): with the option on, ClientOptions +0xF8 read (CALL 0x00838210 at
    /// 0x0066634C), zero-extended (0x00666357) and pushed as the int 1 (CALL 0x00A2D650 at 0x0066635B).
    #[test]
    fn get_show_special_move_floaties_0x00666340_pushes_1_when_on() {
        use crate::scripting::commands::GET_SHOW_SPECIAL_MOVE_FLOATIES;
        let mut w = crate::world::World::default();
        w.interface.show_special_move_floaties = true;
        let (result, stack) = run_no_arguments_in(&mut w, GET_SHOW_SPECIAL_MOVE_FLOATIES, &[]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(1)]);
    }

    /// GetShowSpecialMoveFloaties (0x00666340): with the option off, the int 0.
    #[test]
    fn get_show_special_move_floaties_0x00666340_pushes_0_when_off() {
        use crate::scripting::commands::GET_SHOW_SPECIAL_MOVE_FLOATIES;
        let mut w = crate::world::World::default();
        w.interface.show_special_move_floaties = false;
        let (result, stack) = run_no_arguments_in(&mut w, GET_SHOW_SPECIAL_MOVE_FLOATIES, &[]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(0)]);
    }

    /// GetShowSpecialMoveFloaties (0x00666340) pops nothing: the cells beneath stay, one cell is added, and the
    /// script goes on (0 returned once the push succeeds, 0x00666360..0x00666369).
    #[test]
    fn get_show_special_move_floaties_0x00666340_pops_nothing_and_succeeds() {
        use crate::scripting::commands::GET_SHOW_SPECIAL_MOVE_FLOATIES;
        let mut w = crate::world::World::default();
        w.interface.show_special_move_floaties = true;
        let cells = [I(7), Value::Float(2.5)];
        let (result, stack) = run_no_arguments_in(&mut w, GET_SHOW_SPECIAL_MOVE_FLOATIES, &cells);
        assert!(result.is_ok());
        assert_eq!(stack, [I(7), Value::Float(2.5), I(1)]);
    }

    /// The option is read afresh at each call (0x0066634C): a change between two calls shows in the second.
    #[test]
    fn get_show_special_move_floaties_0x00666340_follows_the_option() {
        use crate::scripting::commands::GET_SHOW_SPECIAL_MOVE_FLOATIES;
        let mut w = crate::world::World::default();
        w.interface.show_special_move_floaties = false;
        assert_eq!(
            run_no_arguments_in(&mut w, GET_SHOW_SPECIAL_MOVE_FLOATIES, &[]).1,
            [I(0)]
        );
        w.interface.show_special_move_floaties = true;
        assert_eq!(
            run_no_arguments_in(&mut w, GET_SHOW_SPECIAL_MOVE_FLOATIES, &[]).1,
            [I(1)]
        );
    }

    /// GetAchievementCount (0x00666810): the id popped (0x00666833) and the record's count (+0x114, loaded at 0x0066687F)
    /// pushed as an int (0x00666896), the cell beneath untouched.
    #[test]
    fn get_achievement_count_0x00666810_pushes_the_records_count() {
        use crate::scripting::commands::GET_ACHIEVEMENT_COUNT_BY_ID;
        let mut w = crate::world::World::default();
        w.interface.achievement_counts.insert(7, 3);
        w.interface.achievement_counts.insert(8, 11);
        let (result, stack) = run_one_argument_in(&mut w, GET_ACHIEVEMENT_COUNT_BY_ID, &[I(5), I(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(3)]);
        let (_, stack) = run_one_argument_in(&mut w, GET_ACHIEVEMENT_COUNT_BY_ID, &[I(8)]);
        assert_eq!(stack, [I(11)]);
    }

    /// An achievements table (268) of one row, id 3, named "ACH_C", whose `UnlockedAt` is 5.
    struct OneAchievement;

    impl crate::world::game::Data for OneAchievement {
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == super::ACHIEVEMENTS).then_some(1)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == super::ACHIEVEMENTS && index == 0).then_some(3)
        }
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == super::ACHIEVEMENTS && column == "UnlockedAt" && row == 3).then_some(5)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == super::ACHIEVEMENTS && column == "AchievementID" && row == 3).then(|| "ACH_C".to_owned())
        }
        fn string(&self, _: i32) -> Option<String> {
            None
        }
    }

    /// The count GetAchievementCount reads is the one IncrementAchievementCountByID (0x0047EB30) keeps, held at the
    /// record's target once reached: 4, then 4 more, on a target of 5 answer 4, then 5.
    #[test]
    fn get_achievement_count_0x00666810_reads_the_count_increment_keeps() {
        use crate::scripting::commands::{GET_ACHIEVEMENT_COUNT_BY_ID, INCREMENT_ACHIEVEMENT_COUNT_BY_ID};
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        use std::sync::Arc;
        let mut ops = Vec::new();
        for _ in 0..2 {
            ops.push(Op::Const(I(4)));
            ops.push(Op::Const(I(3)));
            ops.push(Op::Action {
                command: INCREMENT_ACHIEVEMENT_COUNT_BY_ID,
                args: 2,
            });
            ops.push(Op::Const(I(3)));
            ops.push(Op::Action {
                command: GET_ACHIEVEMENT_COUNT_BY_ID,
                args: 1,
            });
        }
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut w = crate::world::World::default();
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut w);
        functions.data = Some(&OneAchievement);
        assert!(machine.run(&script, &mut functions).is_ok());
        // Each increment's answer (FALSE, then TRUE as it unlocks) under the count read after it.
        assert_eq!(machine.stack().to_vec(), [I(0), I(4), I(1), I(5)]);
    }

    /// An id with no count (never incremented, negative, or past the records: GetAchievement's default record,
    /// 0x0047A790) answers 0.
    #[test]
    fn get_achievement_count_0x00666810_answers_0_for_an_id_without_a_count() {
        use crate::scripting::commands::GET_ACHIEVEMENT_COUNT_BY_ID;
        let mut w = crate::world::World::default();
        w.interface.achievement_counts.insert(7, 3);
        for id in [0, 8, -1, 100_000] {
            let (result, stack) = run_one_argument_in(&mut w, GET_ACHIEVEMENT_COUNT_BY_ID, &[I(id)]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(0)], "id {id}");
        }
    }

    /// A top cell that is no int (or none) fails the command with -639 (0x0066683C), nothing pushed.
    #[test]
    fn get_achievement_count_0x00666810_fails_the_script_when_the_pop_fails() {
        use crate::scripting::commands::GET_ACHIEVEMENT_COUNT_BY_ID;
        for cells in [vec![], vec![Value::String("7".into())], vec![Value::Float(7.0)]] {
            assert!(run_one_argument(GET_ACHIEVEMENT_COUNT_BY_ID, &cells).0.is_err());
        }
    }

    /// GetGamePlotAssist (0x00666B10): the dword at ClientOptions +0xA8 (SmartData::Attribute::Get at 0x00666B1C) pushed
    /// as it is (StackPushInteger at 0x00666B28): no clamp, no mapping.
    #[test]
    fn get_game_plot_assist_0x00666b10_pushes_the_option_as_it_is() {
        use crate::scripting::commands::GET_GAME_PLOT_ASSIST;
        for level in [0, 1, 2, 7, -3] {
            let mut w = crate::world::World::default();
            w.interface.plot_assist = level;
            let (result, stack) = run_no_arguments_in(&mut w, GET_GAME_PLOT_ASSIST, &[]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(level)], "level {level}");
        }
    }

    /// GetGamePlotAssist (0x00666B10) pops nothing: the cells beneath stay, one cell is added, and the script goes on (0
    /// returned once the push succeeds, 0x00666B2D..0x00666B36).
    #[test]
    fn get_game_plot_assist_0x00666b10_pops_nothing_and_succeeds() {
        use crate::scripting::commands::GET_GAME_PLOT_ASSIST;
        let mut w = crate::world::World::default();
        w.interface.plot_assist = 2;
        let cells = [I(7), Value::String("s".into())];
        let (result, stack) = run_no_arguments_in(&mut w, GET_GAME_PLOT_ASSIST, &cells);
        assert!(result.is_ok());
        assert_eq!(stack, [I(7), Value::String("s".into()), I(2)]);
    }

    /// The option is read afresh at each call (0x00666B1C): a change between two calls shows in the second.
    #[test]
    fn get_game_plot_assist_0x00666b10_follows_the_option() {
        use crate::scripting::commands::GET_GAME_PLOT_ASSIST;
        let mut w = crate::world::World::default();
        w.interface.plot_assist = 0;
        assert_eq!(run_no_arguments_in(&mut w, GET_GAME_PLOT_ASSIST, &[]).1, [I(0)]);
        w.interface.plot_assist = 2;
        assert_eq!(run_no_arguments_in(&mut w, GET_GAME_PLOT_ASSIST, &[]).1, [I(2)]);
    }

    /// GetTimePlayedSecond (0x00666B40): `ForScript_GetPlayTime` (CALL 0x0069D340 at 0x00666B57) pushed as an int: the
    /// whole seconds played since the play time was reset.
    #[test]
    fn get_time_played_second_0x00666b40_pushes_the_play_time() {
        use crate::scripting::commands::GET_PLAY_TIME;
        let mut w = crate::world::World::default();
        w.tick(5.0);
        w.reset_play_time();
        w.tick(47.0);
        let (result, stack) = run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(42)]);
    }

    /// The count is of whole seconds crossed since the reset's sample (the truncation at 0x0069D355, the change added at
    /// 0x0069D368): reset at 10.7 s, 10.9 s answers 0 and 11.1 s answers 1.
    #[test]
    fn get_time_played_second_0x00666b40_counts_whole_seconds_crossed() {
        use crate::scripting::commands::GET_PLAY_TIME;
        let mut w = crate::world::World::default();
        w.tick(10.7);
        w.reset_play_time();
        w.tick(10.9);
        assert_eq!(run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]).1, [I(0)]);
        w.tick(11.1);
        assert_eq!(run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]).1, [I(1)]);
    }

    /// A reading does not reset the count: two readings 3 s apart differ by 3, and the same instant read twice answers the
    /// same.
    #[test]
    fn get_time_played_second_0x00666b40_reading_does_not_reset_the_count() {
        use crate::scripting::commands::GET_PLAY_TIME;
        let mut w = crate::world::World::default();
        w.reset_play_time();
        w.tick(4.0);
        assert_eq!(run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]).1, [I(4)]);
        assert_eq!(run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]).1, [I(4)]);
        w.tick(7.0);
        assert_eq!(run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]).1, [I(7)]);
    }

    /// GetTimePlayedSecond (0x00666B40) pops nothing: the cells beneath stay, one cell is added, and the script goes on (0
    /// returned once the push succeeds, 0x00666B68..0x00666B71).
    #[test]
    fn get_time_played_second_0x00666b40_pops_nothing_and_succeeds() {
        use crate::scripting::commands::GET_PLAY_TIME;
        let mut w = crate::world::World::default();
        w.reset_play_time();
        w.tick(2.0);
        let cells = [I(9), Value::Float(1.5)];
        let (result, stack) = run_no_arguments_in(&mut w, GET_PLAY_TIME, &cells);
        assert!(result.is_ok());
        assert_eq!(stack, [I(9), Value::Float(1.5), I(2)]);
    }

    /// BuyDownload (0x00666B80) with no online store target (OnlineFeatures +0x6D24 null, `JZ` at 0x00666C15): FALSE
    /// (EDI cleared at 0x00666BCC, pushed at 0x00666C5A), whether the name is empty or not.
    #[test]
    fn buy_download_0x00666b80_answers_false_with_no_store() {
        use crate::scripting::commands::BUY_DOWNLOAD;
        for name in ["", "dlc_stone_prisoner"] {
            let (result, stack) = run_one_argument(BUY_DOWNLOAD, &[Value::String(name.into())]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(0)], "name {name:?}");
        }
    }

    /// BuyDownload (0x00666B80) pops the name alone (StackPopString at 0x00666BCE): the cells beneath stay, one int is
    /// pushed, and the script goes on (0 at 0x00666C81).
    #[test]
    fn buy_download_0x00666b80_pops_the_name_alone() {
        use crate::scripting::commands::BUY_DOWNLOAD;
        let cells = [I(5), Value::String("under".into()), Value::String("dlc".into())];
        let (result, stack) = run_one_argument(BUY_DOWNLOAD, &cells);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), Value::String("under".into()), I(0)]);
    }

    /// A top cell that is no string (an int, a resource, none) fails the command with -639 (0x00666BE8), nothing pushed.
    #[test]
    fn buy_download_0x00666b80_fails_the_script_when_the_pop_fails() {
        use crate::scripting::commands::BUY_DOWNLOAD;
        for cells in [vec![], vec![I(7)], vec![Value::Resource("dlc".into())]] {
            assert!(run_one_argument(BUY_DOWNLOAD, &cells).0.is_err());
        }
    }

    /// SetLocName run as a script runs it: whether the command succeeded, and the stack it left.
    fn set_loc_name_run(w: &mut crate::world::World, args: &[Value]) -> (bool, Vec<Value>) {
        use crate::scripting::commands::SET_LOC_NAME;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_LOC_NAME,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        (ran.is_ok(), machine.stack().to_vec())
    }

    fn name_strref(w: &mut crate::world::World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call(
            w,
            hero,
            crate::scripting::commands::GET_NAME_STRREF,
            &[Value::Object(o)],
        )
    }

    /// `ScriptCommand::SETLOCNAME` 0x00664440: the object's name attribute (+0xD4) is given the id through slot +0x130
    /// (0x00699F80), which GetNameStrref reads back; the command pushes nothing.
    #[test]
    fn set_loc_name_0x00664440_gives_the_object_the_strref() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        let (ok, stack) = set_loc_name_run(&mut w, &[Value::Object(c), I(1234)]);
        assert!(ok);
        assert!(stack.is_empty(), "{stack:?}");
        assert_eq!(name_strref(&mut w, c), [I(1234)]);
        let (ok, _) = set_loc_name_run(&mut w, &[Value::Object(c), I(77)]);
        assert!(ok);
        assert_eq!(name_strref(&mut w, c), [I(77)], "a second call replaces the first");
    }

    /// 0x00664440: the LocString is built with empty text (`LocString::LocString` 0x004D1C70), so a name SetName gave is gone.
    #[test]
    fn set_loc_name_0x00664440_clears_the_name_set_name_gave() {
        use crate::scripting::commands::{GET_NAME, SET_NAME};
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        crate::test_support::call(&mut w, hero, SET_NAME, &[Value::Object(c), Value::String("Rex".into())]);
        assert_eq!(w.get(c).unwrap().strings.get("name").map(String::as_str), Some("Rex"));
        let (ok, _) = set_loc_name_run(&mut w, &[Value::Object(c), I(1234)]);
        assert!(ok);
        assert_eq!(w.get(c).unwrap().strings.get("name"), None);
        let name = crate::test_support::call(&mut w, hero, GET_NAME, &[Value::Object(c)]);
        assert_ne!(name, [Value::String("Rex".into())]);
    }

    /// 0x00664440 looks the id up with `GetObjectById` (0x005D5BE0), any object, and the slot is CCObject's: a placeable and a
    /// waypoint take the name as a creature does.
    #[test]
    fn set_loc_name_0x00664440_names_any_kind_of_object() {
        use crate::world::state::object::ObjectType;
        let (mut w, area) = crate::test_support::world();
        for kind in [ObjectType::Placeable, ObjectType::Waypoint, ObjectType::Item] {
            let o = w.add(kind, "o", "o", area, crate::math::Vec3::ZERO);
            let (ok, _) = set_loc_name_run(&mut w, &[Value::Object(o), I(500)]);
            assert!(ok);
            assert_eq!(name_strref(&mut w, o), [I(500)], "{kind:?}");
        }
    }

    /// 0x00664440 passes the int to the LocString as it is (0x006644BC..0x006644C5, no compare): 0, a negative id and one no
    /// talk table has are all stored.
    #[test]
    fn set_loc_name_0x00664440_does_not_check_the_strref() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        for id in [0, -5, 0x7FFF_FFF0] {
            let (ok, _) = set_loc_name_run(&mut w, &[Value::Object(c), I(id)]);
            assert!(ok);
            assert_eq!(name_strref(&mut w, c), [I(id)]);
        }
    }

    /// 0x00664440: an id with no object (`JZ` at 0x006644BA) skips the name and answers 0 (0x006644F4): no failure, nothing set.
    #[test]
    fn set_loc_name_0x00664440_no_object_does_nothing_and_succeeds() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        let (ok, stack) = set_loc_name_run(
            &mut w,
            &[Value::Object(crate::scripting::value::OBJECT_INVALID), I(1234)],
        );
        assert!(ok, "the command does not fail");
        assert!(stack.is_empty());
        assert_eq!(name_strref(&mut w, c), [I(-1)], "no other object named");
        assert!(w.interface.names.is_empty());
    }

    /// 0x00664440: a first cell that is no object (`StackPopObject`, `JNZ` at 0x00664489 not taken) or a second that is no int
    /// (`JZ` at 0x006644A4) fails the command with -639 (0x0066448B), and the name is not set.
    #[test]
    fn set_loc_name_0x00664440_a_bad_cell_fails_the_command() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        let (ok, _) = set_loc_name_run(&mut w, &[I(5), I(1234)]);
        assert!(!ok, "no object first");
        let (ok, _) = set_loc_name_run(&mut w, &[Value::Object(c), Value::String("x".into())]);
        assert!(!ok, "no int second");
        assert_eq!(name_strref(&mut w, c), [I(-1)]);
    }

    /// abi_base (table 1) `AbilityType` for the clear's tests: 100 a talent, 101 a spell, 102 a skill, 103 an item ability,
    /// 104 of type 5 (no vector of its own).
    struct ClearRows;

    impl crate::world::game::Data for ClearRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            use crate::game::combat::abilities::{ITEM, SKILL, SPELL, TALENT};
            if table != 1 || column != "AbilityType" {
                return None;
            }
            match row {
                100 => Some(TALENT),
                101 => Some(SPELL),
                102 => Some(SKILL),
                103 => Some(ITEM),
                104 => Some(5),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// CharGen_ClearAbilityList run by the hero over `cells` (after a 5 pushed below them) as an ACTION of `cells.len()`
    /// arguments, with [`ClearRows`]: whether it succeeded, and the stack it left.
    fn clear_ability_list_run(w: &mut crate::world::World, cells: &[Value]) -> (bool, Vec<Value>) {
        use crate::scripting::commands::CHAR_GEN_CLEAR_ABILITY_LIST;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops = vec![Op::Const(I(5))];
        ops.extend(cells.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: CHAR_GEN_CLEAR_ABILITY_LIST,
            args: cells.len() as u8,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        f.data = Some(&ClearRows);
        let ran = machine.run(&script, &mut f);
        (ran.is_ok(), machine.stack().to_vec())
    }

    /// An object of `kind` holding abilities 100 to 103 (talent, spell, skill, item).
    fn holder(w: &mut crate::world::World, area: u32, kind: crate::world::state::object::ObjectType) -> u32 {
        let o = w.add(kind, "o", "o", area, crate::math::Vec3::ZERO);
        for a in [100, 101, 102, 103] {
            w.get_mut(o).unwrap().abilities.add_ability(a);
        }
        o
    }

    fn held(w: &crate::world::World, o: u32) -> Vec<i32> {
        let mut v: Vec<i32> = w.get(o).unwrap().abilities.iter().copied().collect();
        v.sort_unstable();
        v
    }

    /// 0x0066A0D0 hands the kind (pushed at 0x0066A133) to `ForScript_CharGen_ClearAbilityList` (CALL 0x0071F160 at
    /// 0x0066A141): kind 1 to 3 empties that vector alone (talents, spells, skills), the others kept.
    #[test]
    fn clear_ability_list_0x0066a0d0_kind_1_to_3_empties_that_vector() {
        use crate::game::combat::abilities::{SKILL, SPELL, TALENT};
        for (kind, left) in [
            (TALENT, [101, 102, 103]),
            (SPELL, [100, 102, 103]),
            (SKILL, [100, 101, 103]),
        ] {
            let (mut w, area) = crate::test_support::world();
            let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
            let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(c), I(kind)]);
            assert!(ok);
            assert_eq!(held(&w, c), left, "kind {kind}");
        }
    }

    /// The object alone (`CMP argc,1 / JLE` at 0x0066A106): no kind popped, kind 0 (0x0066A0FE), the talents', spells' and
    /// skills' vectors emptied, the item ability kept; the cell below is not taken for a kind.
    #[test]
    fn clear_ability_list_0x0066a0d0_without_a_kind_clears_as_kind_0() {
        let (mut w, area) = crate::test_support::world();
        let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
        let (ok, stack) = clear_ability_list_run(&mut w, &[Value::Object(c)]);
        assert!(ok);
        assert_eq!(stack, [I(5)], "the 5 below is not popped as the kind");
        assert_eq!(held(&w, c), [103]);
        let d = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
        let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(d), I(0)]);
        assert!(ok);
        assert_eq!(held(&w, d), [103], "an explicit 0 the same");
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066A12D): a placeable keeps its abilities, and an id with no object or
    /// OBJECT_INVALID changes nothing; the command succeeds.
    #[test]
    fn clear_ability_list_0x0066a0d0_anything_not_a_creature_is_left_alone() {
        let (mut w, area) = crate::test_support::world();
        let p = holder(&mut w, area, crate::world::state::object::ObjectType::Placeable);
        let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
        for o in [p, crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000] {
            let (ok, stack) = clear_ability_list_run(&mut w, &[Value::Object(o), I(0)]);
            assert!(ok, "{o:#x}");
            assert_eq!(stack, [I(5)]);
        }
        assert_eq!(held(&w, p), [100, 101, 102, 103]);
        assert_eq!(held(&w, c), [100, 101, 102, 103]);
    }

    /// A first cell that is no object (`JNZ` at 0x0066A0EC not taken) fails the command, -639 (0x0066A0EE); nothing removed.
    #[test]
    fn clear_ability_list_0x0066a0d0_a_first_cell_no_object_fails() {
        let (mut w, area) = crate::test_support::world();
        let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
        let (ok, _) = clear_ability_list_run(&mut w, &[I(c as i32), I(0)]);
        assert!(!ok);
        assert_eq!(held(&w, c), [100, 101, 102, 103]);
    }

    /// With two arguments, a kind that is no int (`JZ 0x0066A0EE` at 0x0066A11A) fails the command with -639; nothing removed.
    #[test]
    fn clear_ability_list_0x0066a0d0_a_kind_no_int_fails() {
        let (mut w, area) = crate::test_support::world();
        let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
        let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(c), Value::Float(1.0)]);
        assert!(!ok);
        assert_eq!(held(&w, c), [100, 101, 102, 103]);
    }

    /// `ForScript_CharGen_ClearAbilityList` (0x0071F160): a kind of 4 or more, negative ones too (compared unsigned, `JNC`
    /// at 0x0071F17C), leaves the loop's bounds at 0..0: nothing removed, the item abilities' kind 4 included.
    #[test]
    fn clear_ability_list_0x0071f160_a_kind_of_4_or_more_or_negative_clears_nothing() {
        use crate::game::combat::abilities::ITEM;
        for kind in [ITEM, 5, -1] {
            let (mut w, area) = crate::test_support::world();
            let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
            let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(c), I(kind)]);
            assert!(ok);
            assert_eq!(held(&w, c), [100, 101, 102, 103], "kind {kind}");
        }
    }

    /// 0x0071F160's vectors are `GetAbilityVector`'s (0x007199D0 through the thunk called at 0x0071F190): an ability whose
    /// type is outside 1 to 4 is held in the talents' vector, so kind 1 and kind 0 remove it and kind 3 does not.
    #[test]
    fn clear_ability_list_0x0071f160_a_type_past_4_is_in_the_talents_vector() {
        use crate::game::combat::abilities::{SKILL, TALENT};
        for (kind, left) in [(TALENT, vec![101]), (0, vec![]), (SKILL, vec![101, 104])] {
            let (mut w, area) = crate::test_support::world();
            let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
            for a in [104, 101] {
                w.get_mut(c).unwrap().abilities.add_ability(a);
            }
            let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(c), I(kind)]);
            assert!(ok);
            assert_eq!(held(&w, c), left, "kind {kind}");
        }
    }

    /// Each ability goes through `RemoveAbility` (CALL 0x0071EF00 at 0x0071F1D0, mode 1), which empties its slots on the
    /// current quickbar (`RemoveQuickslotsFor` 0x0062BFA0); a kept ability's slot stays.
    #[test]
    fn clear_ability_list_0x0071f160_empties_the_removed_abilities_quickslots() {
        use crate::gui::quickbar::QuickSlot;
        let (mut w, area) = crate::test_support::world();
        let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
        let bar = w.interface.quickbars.entry(c).or_default();
        bar.slots.insert((0, 0), QuickSlot::ability(100));
        bar.slots.insert((0, 1), QuickSlot::ability(103));
        let (ok, _) = clear_ability_list_run(&mut w, &[Value::Object(c), I(0)]);
        assert!(ok);
        let mut slots: Vec<_> = w.interface.quickbars[&c]
            .slots
            .iter()
            .map(|(k, s)| (*k, s.ability))
            .collect();
        slots.sort_unstable();
        assert_eq!(slots, [((0, 1), 103)]);
    }

    /// `XOR EAX,EAX` at 0x0066A146: the command answers 0 and pushes nothing, the cell below its arguments left alone.
    #[test]
    fn clear_ability_list_0x0066a0d0_pushes_nothing() {
        let (mut w, area) = crate::test_support::world();
        let c = holder(&mut w, area, crate::world::state::object::ObjectType::Creature);
        let (ok, stack) = clear_ability_list_run(&mut w, &[Value::Object(c), I(2)]);
        assert!(ok);
        assert_eq!(stack, [I(5)]);
    }

    /// GetCanLevelUp run by the hero over `cell`, after a 5 pushed below it: whether it succeeded, and the stack it left.
    fn get_can_level_up_run(w: &mut crate::world::World, cell: Value) -> (bool, Vec<Value>) {
        use crate::scripting::commands::GET_CAN_LEVEL_UP;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let ops = vec![
            Op::Const(I(5)),
            Op::Const(cell),
            Op::Action {
                command: GET_CAN_LEVEL_UP,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        (ran.is_ok(), machine.stack().to_vec())
    }

    /// A creature given `points` attribute points (property 34, base) and run through SetCanLevelUp, which works the flag
    /// out (`UpdateCanLevelUp` 0x006ACA10).
    fn leveller(w: &mut crate::world::World, area: u32, points: f32) -> u32 {
        let c = crate::test_support::creature(w, area, 0, crate::math::Vec3::ZERO);
        set_points(w, c, points);
        c
    }

    fn set_points(w: &mut crate::world::World, c: u32, points: f32) {
        use crate::scripting::commands::SET_CAN_LEVEL_UP;
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((34, crate::world::properties::BASE), points);
        let hero = w.hero();
        crate::test_support::call(w, hero, SET_CAN_LEVEL_UP, &[Value::Object(c), I(1)]);
    }

    /// 0x0066B8D9..0x0066B8DE: the creature's +0xB84 byte, 0 or 1: set where its points add to more than 0, clear where none.
    #[test]
    fn get_can_level_up_0x0066b8a0_answers_the_creatures_flag() {
        let (mut w, area) = crate::test_support::world();
        let up = leveller(&mut w, area, 1.0);
        let not = leveller(&mut w, area, 0.0);
        assert_eq!(
            get_can_level_up_run(&mut w, Value::Object(up)),
            (true, vec![I(5), I(1)])
        );
        assert_eq!(
            get_can_level_up_run(&mut w, Value::Object(not)),
            (true, vec![I(5), I(0)])
        );
    }

    /// The command reads the stored byte: points spent are seen only after the flag is worked out again (SetCanLevelUp).
    #[test]
    fn get_can_level_up_0x0066b8a0_reads_the_stored_flag_not_the_points() {
        let (mut w, area) = crate::test_support::world();
        let c = leveller(&mut w, area, 2.0);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((34, crate::world::properties::BASE), 0.0);
        assert_eq!(
            get_can_level_up_run(&mut w, Value::Object(c)).1,
            [I(5), I(1)],
            "not yet worked out"
        );
        set_points(&mut w, c, 0.0);
        assert_eq!(get_can_level_up_run(&mut w, Value::Object(c)).1, [I(5), I(0)]);
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066B8D1): 0 (ESI zeroed at 0x0066B8C8) for a placeable, an id with no
    /// object, OBJECT_INVALID and a creature destroyed after its flag was set.
    #[test]
    fn get_can_level_up_0x0066b8a0_anything_not_a_creature_answers_zero() {
        let (mut w, area) = crate::test_support::world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            crate::math::Vec3::ZERO,
        );
        w.interface.can_level_up.insert(p);
        let gone = leveller(&mut w, area, 1.0);
        assert_eq!(get_can_level_up_run(&mut w, Value::Object(gone)).1, [I(5), I(1)]);
        w.destroy(gone);
        for o in [p, gone, crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000] {
            assert_eq!(
                get_can_level_up_run(&mut w, Value::Object(o)),
                (true, vec![I(5), I(0)]),
                "{o:#x}"
            );
        }
    }

    /// A top cell that is no object (`StackPopObject` fails, `JNZ` at 0x0066B8B2 not taken) fails the command (0x0066B8B4).
    #[test]
    fn get_can_level_up_0x0066b8a0_a_cell_that_is_no_object_fails() {
        let (mut w, _) = crate::test_support::world();
        assert!(!get_can_level_up_run(&mut w, I(3)).0);
        assert!(!get_can_level_up_run(&mut w, Value::String("x".into())).0);
    }

    /// One cell popped, one int pushed: the 5 below the argument is kept.
    #[test]
    fn get_can_level_up_0x0066b8a0_pops_one_and_pushes_one() {
        let (mut w, area) = crate::test_support::world();
        let c = leveller(&mut w, area, 1.0);
        let (ok, stack) = get_can_level_up_run(&mut w, Value::Object(c));
        assert!(ok);
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], I(5));
    }

    /// SetCanLevelUp run by the hero over `cells` (the first on top, after a 5 pushed below them) with `args` arguments:
    /// whether it succeeded, and the stack it left.
    fn set_can_level_up_run(w: &mut crate::world::World, cells: &[Value], args: u8) -> (bool, Vec<Value>) {
        use crate::scripting::commands::SET_CAN_LEVEL_UP;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops = vec![Op::Const(I(5))];
        ops.extend(cells.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: SET_CAN_LEVEL_UP,
            args,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        (ran.is_ok(), machine.stack().to_vec())
    }

    /// A creature with `points` attribute points (base), its flag not yet worked out.
    fn with_attribute_points(w: &mut crate::world::World, area: u32, points: f32) -> u32 {
        use crate::gui::levelup::ATTRIBUTE_POINTS;
        let c = crate::test_support::creature(w, area, 0, crate::math::Vec3::ZERO);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((ATTRIBUTE_POINTS, crate::world::properties::BASE), points);
        c
    }

    /// `UpdateCanLevelUp` (CALL 0x006ACA10 at 0x00662EF5): the creature's flag is worked out from its points, on where
    /// they add to more than 0, and turned off again once they are spent.
    #[test]
    fn set_can_level_up_0x00662ea0_works_the_flag_out_from_the_points() {
        use crate::gui::levelup::ATTRIBUTE_POINTS;
        let (mut w, area) = crate::test_support::world();
        let c = with_attribute_points(&mut w, area, 2.0);
        assert!(set_can_level_up_run(&mut w, &[Value::Object(c), I(1)], 2).0);
        assert!(w.interface.can_level_up.contains(&c));
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((ATTRIBUTE_POINTS, crate::world::properties::BASE), 0.0);
        assert!(set_can_level_up_run(&mut w, &[Value::Object(c), I(1)], 2).0);
        assert!(!w.interface.can_level_up.contains(&c));
    }

    /// The int popped at 0x00662ED7 is never read: TRUE leaves a creature with no points off, FALSE turns one with points
    /// on.
    #[test]
    fn set_can_level_up_0x00662ea0_the_flag_argument_is_unused() {
        let (mut w, area) = crate::test_support::world();
        let none = with_attribute_points(&mut w, area, 0.0);
        let some = with_attribute_points(&mut w, area, 1.0);
        assert!(set_can_level_up_run(&mut w, &[Value::Object(none), I(1)], 2).0);
        assert!(set_can_level_up_run(&mut w, &[Value::Object(some), I(0)], 2).0);
        assert!(!w.interface.can_level_up.contains(&none));
        assert!(w.interface.can_level_up.contains(&some));
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x00662EF1): a placeable, OBJECT_INVALID or an id with no object is
    /// left alone, its stored flag kept, and the command succeeds, pushing nothing.
    #[test]
    fn set_can_level_up_0x00662ea0_anything_not_a_creature_is_left_alone() {
        let (mut w, area) = crate::test_support::world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            crate::math::Vec3::ZERO,
        );
        w.interface.can_level_up.insert(p);
        for o in [p, crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000] {
            w.interface.level_up_notices.clear();
            assert_eq!(
                set_can_level_up_run(&mut w, &[Value::Object(o), I(0)], 2),
                (true, vec![I(5)]),
                "{o:#x}"
            );
            assert!(w.interface.level_up_notices.is_empty(), "{o:#x}");
        }
        assert!(w.interface.can_level_up.contains(&p));
    }

    /// `CMP argc,2 / JL 0x00662ee0` at 0x00662EC5: a one-argument call pops the object alone, works the flag out, and
    /// leaves the cell below it on the stack.
    #[test]
    fn set_can_level_up_0x00662ea0_one_argument_pops_the_object_alone() {
        let (mut w, area) = crate::test_support::world();
        let c = with_attribute_points(&mut w, area, 1.0);
        assert_eq!(set_can_level_up_run(&mut w, &[Value::Object(c)], 1), (true, vec![I(5)]));
        assert!(w.interface.can_level_up.contains(&c));
        // An int under the object stays, not taken as the flag.
        let d = with_attribute_points(&mut w, area, 1.0);
        assert_eq!(
            set_can_level_up_run(&mut w, &[Value::Object(d), I(7)], 1),
            (true, vec![I(5), I(7)])
        );
        assert!(w.interface.can_level_up.contains(&d));
    }

    /// A top cell that is no object (`JNZ` at 0x00662EBA not taken) or, with two arguments, a second that is no int (`JZ`
    /// at 0x00662EDE) fails the command (-639, 0x00662EBC) before the flag is worked out.
    #[test]
    fn set_can_level_up_0x00662ea0_a_failed_pop_fails_the_command() {
        let (mut w, area) = crate::test_support::world();
        let c = with_attribute_points(&mut w, area, 1.0);
        assert!(!set_can_level_up_run(&mut w, &[I(3), I(1)], 2).0);
        assert!(!set_can_level_up_run(&mut w, &[Value::Object(c), Value::String("x".into())], 2).0);
        assert!(!w.interface.can_level_up.contains(&c));
    }

    /// SetAutoLevelUp run by the hero over `cells` (after a 5 pushed below them): whether it succeeded, and the stack it left.
    fn set_auto_level_up_run(w: &mut crate::world::World, cells: &[Value]) -> (bool, Vec<Value>) {
        use crate::scripting::commands::SET_AUTO_LEVEL_UP;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops = vec![Op::Const(I(5))];
        ops.extend(cells.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: SET_AUTO_LEVEL_UP,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        (ran.is_ok(), machine.stack().to_vec())
    }

    fn get_auto_level_up(w: &mut crate::world::World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call(
            w,
            hero,
            crate::scripting::commands::GET_AUTO_LEVEL_UP,
            &[Value::Object(o)],
        )
    }

    /// A creature with the party's per-member data (+0x1B4, the quick bars here).
    fn member(w: &mut crate::world::World, area: u32) -> u32 {
        let c = crate::test_support::creature(w, area, 0, crate::math::Vec3::ZERO);
        w.interface.quickbars.insert(c, Default::default());
        c
    }

    /// ForScript_SetAutoLevelUp (CALL 0x00719B10 at 0x0066B96E): the int as given on the party data, read back by GetAutoLevelUp;
    /// a later call replaces it.
    #[test]
    fn set_auto_level_up_0x0066b900_stores_the_int_as_given() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        for v in [1, 2, -3, 0] {
            let (ok, _) = set_auto_level_up_run(&mut w, &[Value::Object(c), I(v)]);
            assert!(ok);
            assert_eq!(get_auto_level_up(&mut w, c), [I(v)]);
        }
    }

    /// No party data (`JZ` at 0x00719B17): nothing stored, GetAutoLevelUp still 0.
    #[test]
    fn set_auto_level_up_0x0066b900_a_creature_without_party_data_is_left_alone() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        let (ok, _) = set_auto_level_up_run(&mut w, &[Value::Object(c), I(1)]);
        assert!(ok);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
        assert!(!w.interface.auto_level_up.contains_key(&c));
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066B956): a placeable, an id with no object and a destroyed creature
    /// whose party data's entry is still held change nothing; the command succeeds.
    #[test]
    fn set_auto_level_up_0x0066b900_anything_not_a_creature_changes_nothing() {
        let (mut w, area) = crate::test_support::world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            crate::math::Vec3::ZERO,
        );
        w.interface.quickbars.insert(p, Default::default());
        let gone = member(&mut w, area);
        w.destroy(gone);
        w.interface.quickbars.insert(gone, Default::default());
        for o in [p, gone, crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000] {
            let (ok, stack) = set_auto_level_up_run(&mut w, &[Value::Object(o), I(1)]);
            assert!(ok, "{o:#x}");
            assert_eq!(stack, [I(5)]);
            assert!(!w.interface.auto_level_up.contains_key(&o), "{o:#x}");
        }
    }

    /// A first cell that is no object (`JNZ` at 0x0066B91C not taken) fails the command, -639 (0x0066B91E); nothing set.
    #[test]
    fn set_auto_level_up_0x0066b900_a_first_cell_no_object_fails() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        let (ok, _) = set_auto_level_up_run(&mut w, &[I(c as i32), I(1)]);
        assert!(!ok);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
    }

    /// A second cell that is no int (`JZ 0x0066B91E` at 0x0066B943) fails the command with -639; nothing set.
    #[test]
    fn set_auto_level_up_0x0066b900_a_second_cell_no_int_fails() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        let (ok, _) = set_auto_level_up_run(&mut w, &[Value::Object(c), Value::Float(1.0)]);
        assert!(!ok);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
    }

    /// `XOR EAX,EAX` at 0x0066B973: 0 answered, nothing pushed, the cell below the arguments kept.
    #[test]
    fn set_auto_level_up_0x0066b900_pushes_nothing() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        let (ok, stack) = set_auto_level_up_run(&mut w, &[Value::Object(c), I(1)]);
        assert!(ok);
        assert_eq!(stack, [I(5)]);
    }

    /// GetAutoLevelUp run by the hero over `cell`, after a 5 pushed below it: whether it succeeded, and the stack it left.
    fn get_auto_level_up_run(w: &mut crate::world::World, cell: Value) -> (bool, Vec<Value>) {
        use crate::scripting::commands::GET_AUTO_LEVEL_UP;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let ops = vec![
            Op::Const(I(5)),
            Op::Const(cell),
            Op::Action {
                command: GET_AUTO_LEVEL_UP,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        (ran.is_ok(), machine.stack().to_vec())
    }

    /// `CCCreatureStats::GetAutoLevelUp` (0x0071A1F0, CALL at 0x0066B9CC): a creature with party data answers its value as
    /// set, whatever int it is; one never set answers 0.
    #[test]
    fn get_auto_level_up_0x0066b980_answers_the_party_datas_value() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)], "never set");
        for v in [1, 2, 7, -1, 0] {
            set_auto_level_up_run(&mut w, &[Value::Object(c), I(v)]);
            assert_eq!(get_auto_level_up(&mut w, c), [I(v)]);
        }
    }

    /// No party data (+0x1B4 null, the `JZ` at 0x0071A1F8): 0, even with a value kept for the id.
    #[test]
    fn get_auto_level_up_0x0066b980_a_creature_without_party_data_answers_zero() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        w.interface.auto_level_up.insert(c, 2);
        assert_eq!(get_auto_level_up(&mut w, c), [I(0)]);
    }

    /// `GetCreatureById` (0x005D58C0) null (`JZ` at 0x0066B9B9): 0 for a placeable, an id with no object, OBJECT_INVALID and a
    /// creature destroyed after its value was set, the value and the party data's entry kept for the id.
    #[test]
    fn get_auto_level_up_0x0066b980_anything_not_a_creature_answers_zero() {
        let (mut w, area) = crate::test_support::world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            crate::math::Vec3::ZERO,
        );
        w.interface.quickbars.insert(p, Default::default());
        w.interface.auto_level_up.insert(p, 1);
        let gone = member(&mut w, area);
        set_auto_level_up_run(&mut w, &[Value::Object(gone), I(2)]);
        assert_eq!(get_auto_level_up(&mut w, gone), [I(2)]);
        w.destroy(gone);
        w.interface.quickbars.insert(gone, Default::default());
        w.interface.auto_level_up.insert(gone, 2);
        for o in [p, gone, crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000] {
            assert_eq!(
                get_auto_level_up_run(&mut w, Value::Object(o)),
                (true, vec![I(5), I(0)]),
                "{o:#x}"
            );
        }
    }

    /// A top cell that is no object (`StackPopObject` fails, `JNZ` at 0x0066B99A not taken) fails the command, -639 (0x0066B99C).
    #[test]
    fn get_auto_level_up_0x0066b980_a_cell_that_is_no_object_fails() {
        let (mut w, _) = crate::test_support::world();
        assert!(!get_auto_level_up_run(&mut w, I(3)).0);
        assert!(!get_auto_level_up_run(&mut w, Value::Float(1.0)).0);
    }

    /// One cell popped, one int pushed: the 5 below the argument is kept.
    #[test]
    fn get_auto_level_up_0x0066b980_pops_one_and_pushes_one() {
        let (mut w, area) = crate::test_support::world();
        let c = member(&mut w, area);
        set_auto_level_up_run(&mut w, &[Value::Object(c), I(1)]);
        assert_eq!(
            get_auto_level_up_run(&mut w, Value::Object(c)),
            (true, vec![I(5), I(1)])
        );
    }

    /// Runs 5 then `cell` then OpenStore then `Retn` in `w`: whether the run succeeded, the stack left and the log.
    fn open_store_run(w: &mut crate::world::World, cell: Value) -> (bool, Vec<Value>, Vec<String>) {
        use crate::scripting::commands::OPEN_STORE;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let ops = vec![
            Op::Const(I(5)),
            Op::Const(cell),
            Op::Action {
                command: OPEN_STORE,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(w);
        let ran = machine.run(&script, &mut functions).is_ok();
        let log = std::mem::take(&mut functions.log);
        (ran, machine.stack().to_vec(), log)
    }

    fn add_object(w: &mut crate::world::World, kind: crate::world::state::object::ObjectType) -> u32 {
        let module = w.module();
        w.add(kind, "o", "o", module, crate::math::Vec3::ZERO)
    }

    /// `ScriptCommand::OPENSTORE` 0x0065A8B0: a store (its virtual +0x50 answers the store) is sent OpenStoreMessage
    /// (`Messages::Send` at 0x0065A945), whose handler (0x007EB9D0) binds it to the `Store` token and asks for the
    /// full-screen `Store` GUI: the store screen opens over that store.
    #[test]
    fn open_store_0x0065a8b0_opens_the_store_screen_over_a_store() {
        let mut w = crate::world::World::default();
        let store = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        let (ran, _, log) = open_store_run(&mut w, Value::Object(store));
        assert!(ran);
        assert_eq!(w.interface.store, Some(store));
        assert_eq!(log, ["gui: store"]);
    }

    /// `Store::HandleMessage_OpenStoreMessage` 0x007EB9D0: the `Store` token is bound to each store sent the message,
    /// unconditionally (`TokenManager::SetObject` at 0x007EBA41 overwrites), so a second store opened replaces the first.
    #[test]
    fn handle_message_open_store_message_0x007eb9d0_a_later_store_rebinds_the_token() {
        let mut w = crate::world::World::default();
        let first = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        let second = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        open_store_run(&mut w, Value::Object(first));
        assert_eq!(w.interface.store, Some(first));
        let (ran, _, log) = open_store_run(&mut w, Value::Object(second));
        assert!(ran);
        assert_eq!(w.interface.store, Some(second));
        assert_eq!(log, ["gui: store"]);
        // The first again: the token follows the last store sent the message.
        open_store_run(&mut w, Value::Object(first));
        assert_eq!(w.interface.store, Some(first));
    }

    /// 0x007EB9D0 asks for the full-screen `Store` GUI at every message (`SetFullScreenGUIMessage("Store")` sent at
    /// 0x007EBA9F, no test before it): opening the store already bound asks again, still over that store.
    #[test]
    fn handle_message_open_store_message_0x007eb9d0_asks_for_the_screen_each_time() {
        let mut w = crate::world::World::default();
        let store = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        for _ in 0..2 {
            let (ran, _, log) = open_store_run(&mut w, Value::Object(store));
            assert!(ran);
            assert_eq!(w.interface.store, Some(store));
            assert_eq!(log, ["gui: store"]);
        }
    }

    /// An object that is no store (the virtual +0x50 answers null, `JZ` at 0x0065A921) is sent nothing: the screen is not
    /// opened, and a store opened before is kept.
    #[test]
    fn open_store_0x0065a8b0_an_object_that_is_no_store_opens_nothing() {
        let mut w = crate::world::World::default();
        let store = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        let hero = w.hero();
        let chest = add_object(&mut w, crate::world::state::object::ObjectType::Placeable);
        for o in [hero, chest] {
            let (ran, _, log) = open_store_run(&mut w, Value::Object(o));
            assert!(ran, "{o:#x} does not fail the command");
            assert_eq!(w.interface.store, None, "{o:#x}");
            assert!(log.is_empty());
        }
        open_store_run(&mut w, Value::Object(store));
        open_store_run(&mut w, Value::Object(chest));
        assert_eq!(w.interface.store, Some(store));
    }

    /// An id with no object (`GetObjectById` null, `JZ` at 0x0065A912): OBJECT_INVALID, an id never made and a destroyed
    /// store open nothing, and the command succeeds.
    #[test]
    fn open_store_0x0065a8b0_an_id_with_no_object_opens_nothing() {
        let mut w = crate::world::World::default();
        let gone = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        w.destroy(gone);
        for o in [crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000, gone] {
            let (ran, _, _) = open_store_run(&mut w, Value::Object(o));
            assert!(ran, "{o:#x}");
            assert_eq!(w.interface.store, None, "{o:#x}");
        }
    }

    /// A cell that is no object (`StackPopObject` fails, `JNZ` at 0x0065A8E6 not taken) fails the command, -639
    /// (0x0065A8E8), before anything is looked up: nothing opens.
    #[test]
    fn open_store_0x0065a8b0_a_cell_that_is_no_object_fails() {
        let mut w = crate::world::World::default();
        for cell in [I(1), Value::Float(1.0), Value::String("store".into())] {
            let (ran, _, _) = open_store_run(&mut w, cell);
            assert!(!ran);
            assert_eq!(w.interface.store, None);
        }
    }

    /// OpenStore answers 0 (`XOR EAX,EAX` at 0x0065A95E) on every path past the pop and pushes nothing: the 5 under its
    /// argument is all that is left, whether the object was a store or not.
    #[test]
    fn open_store_0x0065a8b0_pops_its_object_and_pushes_nothing() {
        let mut w = crate::world::World::default();
        let store = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        let hero = w.hero();
        for o in [store, hero, crate::scripting::value::OBJECT_INVALID] {
            let (ran, stack, _) = open_store_run(&mut w, Value::Object(o));
            assert!(ran, "{o:#x}");
            assert_eq!(stack, [I(5)], "{o:#x}");
        }
    }

    /// A hint host: tables 205, 206 and 272, each with rows 1 to 4 whose StrRef (by its column hash alone) is given here;
    /// row 5 of 205 and of 206 has a StrRef of 0 and row 6 of -1.
    struct Hints;

    impl crate::world::game::Data for Hints {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
            if column_hash != super::STRREF_HASH as i32 {
                return None;
            }
            match (table, row) {
                (205 | 206, 5) => Some(0),
                (205 | 206, 6) => Some(-1),
                (205 | 206 | 272, 1..=4) => Some(table * 100 + row),
                _ => None,
            }
        }
    }

    /// Runs SetDeathHint with `cells` (the first on top) and the [`Hints`] host, or none: whether it ran and the stack left.
    fn set_death_hint_with(w: &mut crate::world::World, cells: &[Value], host: bool) -> (bool, Vec<Value>) {
        use crate::scripting::commands::SET_DEATH_HINT;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_DEATH_HINT,
            args: cells.len() as u8,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        if host {
            f.data = Some(&Hints);
        }
        let ran = machine.run(&script, &mut f).is_ok();
        (ran, machine.stack().to_vec())
    }

    /// `ScriptCommand::SETDEATHHINT` 0x00660DC0: the hint is the StrRef (hash 0x406341BE, 0x00660E7A) of the row in the
    /// table, read by the table's int getter (0x00660E82).
    #[test]
    fn set_death_hint_0x00660dc0_reads_the_rows_strref_by_its_hash() {
        assert_eq!(super::set_death_hint(&Hints, 272, 3), Some(27203));
        assert_eq!(super::set_death_hint(&Hints, 205, 1), Some(20501));
    }

    /// One argument: the table stays 205, deathhints (0x00660E1D), the second pop skipped (`JL` at 0x00660E25).
    #[test]
    fn set_death_hint_0x00660dc0_takes_table_205_with_one_argument() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_death_hint_with(&mut w, &[I(2)], true);
        assert!(ran);
        assert_eq!(w.interface.death_hint, Some(20502));
    }

    /// Two arguments: the second is popped (0x00660E32) and is the table.
    #[test]
    fn set_death_hint_0x00660dc0_takes_the_second_argument_as_the_table() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_death_hint_with(&mut w, &[I(2), I(272)], true);
        assert!(ran);
        assert_eq!(w.interface.death_hint, Some(27202));
    }

    /// The StrRef read is made a LocString as it is (0x00660E88-0x00660E91): 0 and a negative one are set too.
    #[test]
    fn set_death_hint_0x00660dc0_sets_a_strref_of_0_or_below() {
        let mut w = crate::world::World::default();
        set_death_hint_with(&mut w, &[I(1)], true);
        set_death_hint_with(&mut w, &[I(5)], true);
        assert_eq!(w.interface.death_hint, Some(0));
        set_death_hint_with(&mut w, &[I(6)], true);
        assert_eq!(w.interface.death_hint, Some(u32::MAX));
    }

    /// A row the table has not: the getter answers false (`JZ` at 0x00660E86) and the earlier hint stays.
    #[test]
    fn set_death_hint_0x00660dc0_keeps_the_hint_for_a_row_not_found() {
        let mut w = crate::world::World::default();
        set_death_hint_with(&mut w, &[I(3)], true);
        let (ran, _) = set_death_hint_with(&mut w, &[I(99)], true);
        assert!(ran);
        assert_eq!(w.interface.death_hint, Some(20503));
    }

    /// A table the install has not: `FindTable` answers null (`JZ` at 0x00660E6A) and the earlier hint stays; so too with no
    /// tables at all.
    #[test]
    fn set_death_hint_0x00660dc0_keeps_the_hint_for_a_table_not_found() {
        let mut w = crate::world::World::default();
        set_death_hint_with(&mut w, &[I(3), I(272)], true);
        let (ran, _) = set_death_hint_with(&mut w, &[I(3), I(17)], true);
        assert!(ran);
        assert_eq!(w.interface.death_hint, Some(27203));
        let (ran, _) = set_death_hint_with(&mut w, &[I(1)], false);
        assert!(ran);
        assert_eq!(w.interface.death_hint, Some(27203));
    }

    /// After the death screen's close (`GUIDeath::Close` 0x0072E250 empties the hint), a row not found keeps that empty
    /// hint, not the one from before the close; a row found sets its own.
    #[test]
    fn set_death_hint_0x00660dc0_after_gui_death_close_0x0072e250_keeps_the_emptied_hint() {
        let mut w = crate::world::World::default();
        set_death_hint_with(&mut w, &[I(3)], true);
        crate::game_modes::screens::gui_death_close(&mut w.interface);
        let (ran, _) = set_death_hint_with(&mut w, &[I(99)], true);
        assert!(ran);
        assert_eq!(w.interface.death_hint, None);
        set_death_hint_with(&mut w, &[I(2)], true);
        assert_eq!(w.interface.death_hint, Some(20502));
    }

    /// The command pushes nothing (0x00660EC1); a failed pop of either int fails it (-639, 0x00660E00): with nothing to pop,
    /// or a table that is not an int.
    #[test]
    fn set_death_hint_0x00660dc0_pushes_nothing_and_fails_a_failed_pop() {
        let mut w = crate::world::World::default();
        let (ran, stack) = set_death_hint_with(&mut w, &[I(1), I(205)], true);
        assert!(ran);
        assert!(stack.is_empty());
        let (ran, _) = set_death_hint_with(&mut w, &[I(1), st("x")], true);
        assert!(!ran);
        assert_eq!(w.interface.death_hint, Some(20501));
        let (ran, _) = set_death_hint_with(&mut w, &[st("x")], true);
        assert!(!ran);
    }

    /// Runs SetLoadHint with `cells` (the first on top) and the [`Hints`] host, or none: whether it ran and the stack left.
    fn set_load_hint_with(w: &mut crate::world::World, cells: &[Value], host: bool) -> (bool, Vec<Value>) {
        use crate::scripting::commands::SET_LOAD_HINT;
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_LOAD_HINT,
            args: cells.len() as u8,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        if host {
            f.data = Some(&Hints);
        }
        let ran = machine.run(&script, &mut f).is_ok();
        (ran, machine.stack().to_vec())
    }

    /// `ScriptCommand::SETLOADHINT` 0x00660EE0: the hint is the StrRef (hash 0x406341BE, 0x00660F9A) of the row in the
    /// table, read by the table's int getter (0x00660FA2), and set through the command.
    #[test]
    fn set_load_hint_0x00660ee0_reads_the_rows_strref_by_its_hash() {
        assert_eq!(super::set_load_hint(&Hints, 272, 3), Some(27203));
        assert_eq!(super::set_load_hint(&Hints, 206, 1), Some(20601));
        let mut w = crate::world::World::default();
        let (ran, _) = set_load_hint_with(&mut w, &[I(2), I(272)], true);
        assert!(ran);
        assert_eq!(w.interface.load_hint, Some(27202));
    }

    /// One argument: the table stays 206, loadhints (0x00660F3D), the second pop skipped (`JL` at 0x00660F45).
    #[test]
    fn set_load_hint_0x00660ee0_takes_table_206_with_one_argument() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_load_hint_with(&mut w, &[I(2)], true);
        assert!(ran);
        assert_eq!(w.interface.load_hint, Some(20602));
    }

    /// The StrRef read is made a LocString as it is (0x00660FA8-0x00660FB1): 0 and a negative one are set too.
    #[test]
    fn set_load_hint_0x00660ee0_sets_a_strref_of_0_or_below() {
        let mut w = crate::world::World::default();
        set_load_hint_with(&mut w, &[I(1)], true);
        set_load_hint_with(&mut w, &[I(5)], true);
        assert_eq!(w.interface.load_hint, Some(0));
        set_load_hint_with(&mut w, &[I(6)], true);
        assert_eq!(w.interface.load_hint, Some(u32::MAX));
    }

    /// A row the table has not (`JZ` at 0x00660FA6) or a table the install has not (`JZ` at 0x00660F8A), or no tables at
    /// all: the command succeeds and the earlier hint stays.
    #[test]
    fn set_load_hint_0x00660ee0_keeps_the_hint_for_a_row_or_table_not_found() {
        let mut w = crate::world::World::default();
        set_load_hint_with(&mut w, &[I(3)], true);
        let (ran, _) = set_load_hint_with(&mut w, &[I(99)], true);
        assert!(ran);
        assert_eq!(w.interface.load_hint, Some(20603));
        let (ran, _) = set_load_hint_with(&mut w, &[I(3), I(17)], true);
        assert!(ran);
        assert_eq!(w.interface.load_hint, Some(20603));
        let (ran, _) = set_load_hint_with(&mut w, &[I(1)], false);
        assert!(ran);
        assert_eq!(w.interface.load_hint, Some(20603));
    }

    /// Each found row replaces the hint whole: the last found is kept, and the death hint's command leaves it.
    #[test]
    fn set_load_hint_0x00660ee0_the_last_found_row_wins() {
        let mut w = crate::world::World::default();
        set_load_hint_with(&mut w, &[I(3)], true);
        set_load_hint_with(&mut w, &[I(4), I(272)], true);
        assert_eq!(w.interface.load_hint, Some(27204));
        set_death_hint_with(&mut w, &[I(1)], true);
        assert_eq!(w.interface.load_hint, Some(27204));
        set_load_hint_with(&mut w, &[I(1)], true);
        assert_eq!(w.interface.load_hint, Some(20601));
    }

    /// The command pushes nothing (0x00660FD7); a failed pop of either int fails it (-639, 0x00660F20) and sets nothing.
    #[test]
    fn set_load_hint_0x00660ee0_pushes_nothing_and_fails_a_failed_pop() {
        let mut w = crate::world::World::default();
        let (ran, stack) = set_load_hint_with(&mut w, &[I(1), I(206)], true);
        assert!(ran);
        assert!(stack.is_empty());
        let (ran, _) = set_load_hint_with(&mut w, &[I(2), st("x")], true);
        assert!(!ran);
        assert_eq!(w.interface.load_hint, Some(20601));
        let (ran, _) = set_load_hint_with(&mut w, &[st("x")], true);
        assert!(!ran);
        assert_eq!(w.interface.load_hint, Some(20601));
    }
}
