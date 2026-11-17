//! The script functions of the interface, by their numbers in script.ldf.

use super::{GUI_HIGHLIGHTS, GameMode};
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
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
use crate::scripting::machine::Machine;
use crate::world::state::object::ObjectType;

/// The achievements table (`achievements.gda`, table 268, 0x10C): `InitializeOfflineAchievements` 0x00486B80 finds it by the
/// `PUSH 0x10c` at 0x00486BC5.
pub(crate) const ACHIEVEMENTS: i32 = 268;
/// The classes table (`classes.gda`, table 3).
pub(crate) const CLASSES: i32 = 3;

/// The most achievements the initialiser takes from the table, the exe's own limit and no cell of the table (`CMP EDI,
/// 0x190` at 0x00486BE8; a longer table's count is set to it at 0x00486C8C).
pub(super) const MAX_ACHIEVEMENTS: i32 = 400;
/// The target of a record whose row's `UnlockedAt` is below 0 (the dword stored at 0x0048749B).
pub(super) const NO_ACHIEVEMENT_TARGET: i32 = -1;
/// The `UnlockedAt` the rows start from, kept where the table has no such cell (the local set at 0x00486E40, which the
/// getter called at 0x00486F92 writes over).
pub(crate) const FIRST_ACHIEVEMENT_TARGET: i32 = 1;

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
pub(crate) fn unlock_achievement_by_index(
    ui: &mut super::Interface,
    data: Option<&dyn crate::world::game::Data>,
    id: i32,
) {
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
pub(crate) fn achievement_target(data: &dyn crate::world::game::Data, id: i32) -> i32 {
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
pub(crate) fn achievement_id(data: &dyn crate::world::game::Data, name: &str) -> Option<i32> {
    initialize_offline_achievements(data)?
        .into_iter()
        .filter(|&id| id >= 0 && achievement_name(data, id).is_some_and(|n| n == name))
        .min()
}

/// The largest `ID` of the achievements table: the online layer's offline loader sizes its array of records to it plus one,
/// so every id from 0 to it has a record. Of the rows the initialiser reads, and never below 0 (the running largest starts
/// at 0, `XOR EBX, EBX` at 0x00486CA8, and only a larger id replaces it, 0x00486CD5).
pub(crate) fn largest_achievement_id(data: &dyn crate::world::game::Data) -> Option<i32> {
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

pub(crate) const NOTHING_YET: &[(u16, u8)] = &[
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
pub(crate) const GUIS: &[(u16, u8, &str)] = &[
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
    pub(crate) fn set_atmosphere(&mut self, param: i32, value: [f32; 3]) {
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
}

/// `ScriptCommand::PlayOrStopMusic` (0x0065CFD0), PlayMusic's and StopMusic's one handler: the name popped as a string
/// (StackPopString, CALL 0x00A2F4C0 at 0x0065D01A), a cell that is no string (a resource's included) or an empty stack
/// failing the command with -639 (0x0065D034). Then only `SoundManager::Get` (0x005B9020), its answer unused, and 0: no music
/// is played or stopped (DAOLib sounds.md); music is the area's and its music-volume triggers'.
pub(crate) fn play_or_stop_music(m: &mut Machine) -> Result<(), String> {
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

/// The atmosphere commands (`ScriptCommand::SETATMOSPHERE` 0x00664A10, `SETATMOSPHERE_RGB` 0x00664D60, `RESETATMOSPHERE`
/// 0x00664E80): the controlled creature's area is looked up before anything else.
#[cfg(test)]
mod atmosphere_tests {
    use crate::gui::script_commands::{CLOUD_COLOUR, CLOUD_COLOUR_FLOATS, FOG_COLOUR, SUN_COLOUR, SUN_COLOUR_FLOATS};
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::{RESET_ATMOSPHERE, SET_ATMOSPHERE, SET_ATMOSPHERE_RGB};
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Float as F, Int as I};
    use crate::test_support::world;
    use crate::world::World;
    use std::sync::Arc;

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
    use crate::scripting::commands::gui::tests_support::tests::{run_one_argument, show_party_picker_gui};
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;

    /// 0x007183A0's `SetGameMode(0xC, 0, 0)` (CALL 0x006414A0 at 0x007183B1) appends to the controller's stack, first in
    /// first out: a request already filed stays ahead of the picker's.
    #[test]
    fn show_party_picker_message_0x007183a0_queues_behind_an_earlier_request() {
        use crate::gui::GameMode;
        let mut w = crate::world::World::default();
        w.interface.set_game_mode(GameMode::Movie, false);
        let (ran, _, _) = show_party_picker_gui(&mut w, Vec::new());
        assert!(ran, "the command does not fail");
        assert_eq!(
            w.interface.mode_requests.iter().map(|r| r.mode).collect::<Vec<_>>(),
            [GameMode::Movie, GameMode::PartyPicker]
        );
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
        use crate::scripting::commands::names::GET_STRING_BY_STRING_ID;
        use crate::{
            scripting::{
                commands::Functions,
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

    /// StackPopString (0x00A2F4C0) asks for a string's tag 5 (0x00A2F4E7): an int, a float, an object or a resource (tag
    /// 0x60) on top fails the pop, and the command returns -639 (0x0065D034), failing the script.
    #[test]
    fn play_or_stop_music_0x0065cfd0_fails_the_script_without_a_string() {
        use crate::scripting::commands::names::{PLAY_MUSIC, STOP_MUSIC};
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
        use crate::scripting::commands::names::{PLAY_MUSIC, STOP_MUSIC};
        for command in [PLAY_MUSIC, STOP_MUSIC] {
            assert!(run_one_argument(command, &[]).0.is_err());
        }
    }

    /// After the pop only SoundManager::Get (0x0065D03B), its answer unused: no sound is asked of the host, nothing is
    /// printed, and the end-credits music flag stays as it was.
    #[test]
    fn play_or_stop_music_0x0065cfd0_asks_for_no_sound() {
        use crate::scripting::commands::names::{PLAY_MUSIC, STOP_MUSIC};
        use crate::{
            scripting::{
                commands::Functions,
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
        use crate::scripting::commands::names::{PLAY_MUSIC, STOP_MUSIC};
        for command in [PLAY_MUSIC, STOP_MUSIC] {
            let (result, stack) = run_one_argument(command, &[I(5), Value::String("mus_a".into())]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(5)]);
        }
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
        use crate::scripting::commands::names::CHAR_GEN_CLEAR_ABILITY_LIST;
        use crate::scripting::{
            commands::Functions,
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
}
