use crate::scripting::commands::names::{
    DEBUG_SEND_RAW_INPUT_EVENT, DEBUG_SET_CURSOR_POSITION, DEBUG_SPAWN_SCRIPT_DEBUGGER, OPEN_JOURNAL_PRC_TAB,
    PLAY_CUTSCENE, PRELOAD_CHAR_GEN, SCREENSHOT, SEND_ONLINE_SCREEN_SHOT, SEND_ONLINE_TELEMETRY, SEND_TO_RUN_DATABASE,
    SET_LOAD_IMAGE, SHOW_ALL_CODEX_ENTRIES, SHOW_CHAMPIONSHIP_SCOREBOARD_GUI, SHOW_GENERAL_SCOREBOARD_GUI,
    SHOW_TOURNAMENT_SCOREBOARD_GUI, TAKE_SCREENSHOT, UPDATE_ONLINE_STATISTIC,
};

pub(crate) const NOTHING_YET: &[(u16, u8)] = &[
    // TakeScreenshot 0x00653700: needs both strrefs in a talk table and the AutoScreenshots option, then hands a
    // message to the game mode controller; the host writes the file (no game state).
    (TAKE_SCREENSHOT, 5),      // TakeScreenshot: the achievement screenshots
    (SCREENSHOT, 3),           // Screenshot (0x0064E7B0): pops its arguments, takes none
    (SEND_TO_RUN_DATABASE, 1), // SendToRunDatabase: the game's telemetry
    // PreloadCharGen 0x00651770: calls the backend preload (0x007C0480) and pops nothing; a resource warm-up, no state.
    (PRELOAD_CHAR_GEN, 0), // PreloadCharGen: no character generation yet
    (SET_LOAD_IMAGE, 1),   // SetLoadImage: no loading screen
    // ShowAllCodexEntries 0x006658B0 (ForScript_ShowAllCodexEntries 0x00760250: every plot of a codex type, each of its
    // flags set TRUE by SetPlotFlag with no script): a debug command; a census of every .ncs of the install finds no
    // script that calls command 619, so it stays a no-op (the ledger's not-needed rows, 0x006658B0 and 0x00760250).
    (SHOW_ALL_CODEX_ENTRIES, 0), // ShowAllCodexEntries: no codex yet
    // SendOnlineTelemetry 0x00652170 (ForScript_SendOnlineTelemetry 0x0047D4D0: gated on the online layer being on and
    // signed in, then a call to the service): nothing in a GOG install.
    (SEND_ONLINE_TELEMETRY, 3), // SendOnlineTelemetry: no online services
    // UploadScreenshot 0x0066C580: uploads only when signed in to the online service; nothing in a GOG install.
    (SEND_ONLINE_SCREEN_SHOT, 3), // SendOnlineScreenShot
    // UpdateStat 0x00651EC0 (ForScript_UpdateOnlineStatistic 0x0047F5F0: only with the online layer's byte +0xDE
    // (0x0047F62C), it truncates the name to 64 and the text to 255 characters and hands the record to the service):
    // nothing in a GOG install.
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
    // PlayCutscene 0x00651240: pops one object and does nothing else.
    (PLAY_CUTSCENE, 1, "cutscene played"), // PlayCutscene
    // ShowGeneralScoreboardGUI 0x00663030 (scene 0x18), 0x006630D0 championship (0x19), 0x00663170 tournament (0x1A):
    // GUI mode 3, paused, GUI_OPENED. ShowGeneralScoreboardGUI 0x00663030 pops nothing (`RET 0x8` with no stack read)
    // and answers 0; all it does is send `SetFullScreenGUIMessage("GeneralScoreboard")` (the name at 0xB07F58,
    // 0x00663053) to the GUI system (0x0066308A). Left: the scene's opening. `GUIGeneralScoreboard`'s constructor
    // (0x0072D440) gives the scene the movie `GeneralScoreboard`, which the install has not (dev/GUI_SCENES.md, row
    // 0x18: no movie, not met in play), so Paragon keeps no such screen and the message names none; the command is
    // taken, logged, and the script goes on.
    (SHOW_GENERAL_SCOREBOARD_GUI, 0, "general scoreboard"), // ShowGeneralScoreboardGUI
    (SHOW_CHAMPIONSHIP_SCOREBOARD_GUI, 0, "championship scoreboard"), // ShowChampionshipScoreboardGUI
    (SHOW_TOURNAMENT_SCOREBOARD_GUI, 0, "tournament scoreboard"), // ShowTournamentScoreboardGUI
];
