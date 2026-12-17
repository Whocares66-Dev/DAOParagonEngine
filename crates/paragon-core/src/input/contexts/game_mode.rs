use crate::gui::GameMode;
use crate::input::tables::Group;

/// A game mode's group (each mode's Enter, 0x00890CA0 with its class's name); none for loading and the invalid mode.
pub fn mode_group(mode: GameMode, level_up: bool) -> Option<Group> {
    Some(match mode {
        GameMode::Explore => Group::GameModeExplore,
        GameMode::Combat => Group::GameModeCombat,
        GameMode::Dead => Group::GameModeDead,
        GameMode::Gui => Group::GameModeGUI,
        GameMode::Dialog => Group::GameModeDialog,
        GameMode::Cutscene => Group::GameModeCutscene,
        GameMode::FlyCam => Group::GameModeFlyCam,
        GameMode::Fixed => Group::GameModeFixed,
        GameMode::Pregame => Group::GameModePregame,
        GameMode::Movie => Group::GameModeMovie,
        GameMode::CharGen if level_up => Group::GameModeCharGenLevelUp,
        GameMode::CharGen => Group::GameModeCharGen,
        GameMode::PartyPicker => Group::GameModePartyPicker,
        GameMode::Loading | GameMode::Invalid => return None,
    })
}

#[cfg(test)]
mod tests;
