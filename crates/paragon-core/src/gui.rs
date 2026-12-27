//! Script functions of the interface, sound and music, the world map, achievements and the
//! game's own meta state (dev/plan.md, workstream 3): messages on screen, the GUIs scripts open,
//! the level-up and party picker flags, the game mode, the clock.
//!
//! Paragon has no interface, sound, music, cutscenes, movies, world map, achievements or saves
//! yet. Their functions take their arguments and do nothing, and a getter answers "not shown,
//! not unlocked, nothing"; where a setter has a getter, the state is kept here so the two agree.
//! What a player would read on screen goes to the log, as `DEBUG_PrintToScreen` does.

pub mod chains;
pub mod console;
pub mod controller;
pub mod detailed_stats;
pub mod explore_actions;
pub mod explore_targeting;
pub mod floaty;
pub mod full_screen;
mod game_mode;
pub mod hero_stats;
pub mod levelup;
pub mod load_slot;
pub mod mode_effects;
pub mod panels;
pub mod paperdoll;
pub mod pointer;
pub mod portrait;
pub mod quickbar;
pub mod scenes;
pub mod screens;
pub mod script_commands;
pub mod sound;
pub mod system;
pub mod target_cycle;
pub mod text_entry;
pub mod tokens;
pub mod tree;
pub mod views;

pub mod adjacent_character;
#[cfg(test)]
mod contract_tests;
pub mod explore_drag_select;
pub mod explore_target_marker;
pub mod floaty_stats;
pub mod gift;
pub mod interface_queues;
#[cfg(test)]
mod tests;
pub mod tutorials;

mod interface;
mod notifications;

pub use console::console_command;
pub use game_mode::{
    ConversationRequest, ExploreOrCombat, GameMode, ModeData, ModeRequest, ModeSlots, MovieMode, PregameData,
    may_autosave,
};
pub use interface::{
    BracketEntry, CHAMPIONSHIP_SLOTS, ClientOptionsState, GUI_HIGHLIGHTS, Interface, ScoreboardEntry,
    TARGET_REQUIRED_COLOUR, TOURNAMENT_SLOTS,
};
pub use notifications::{
    AlertRequest, ApprovalNotice, FloatyRequest, ItemsReceived, LevelUpNotice, Notice, PartyMade, PopAllFullScreens,
    Popup, PortraitRelease, PortraitRender, QuestBanner, QuestNotice, ResponsesShown,
};

/// The creature local SetPhysicsController writes: the engine's well-known script variable 11, key {0, 0xB} (DAOLib
/// dev/COMBAT.md, "CREATURE_SPAWN_DEAD and PHYSICS_DISABLED in the engine").
pub const PHYSICS_DISABLED: &str = "PHYSICS_DISABLED";

/// The module local the console's runscript writes: the engine's well-known script variable 15.
/// `Console::Command_RunScript` (0x006D8130) builds the key {0, 0xF} (0x006D83DD, 0x006D83E5) for its
/// `ForScript_SetLocalString` (DAOLib dev/COMBAT.md, "CREATURE_SPAWN_DEAD and PHYSICS_DISABLED in the engine": the
/// names registered at 0x004E85D8 to 0x004E8700, id 15 `RUNSCRIPT_VAR`).
pub const RUNSCRIPT_VAR: &str = "RUNSCRIPT_VAR";
