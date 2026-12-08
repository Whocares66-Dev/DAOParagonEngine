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

/// What the tutorial's input group does this frame (`Some(true)` push, `Some(false)` pop): `SetTrainingMode`
/// (0x00692E90) pushes `TrainingTutorialMode` when a session begins (`was` 0, `training` not) in explore or combat (the
/// game mode 0 or 1, 0x00692F7B), Explore's Enter (`entered`) pushes it while the mode is set, and a session ending
/// (`training` 0 after one) pops it.
pub fn training_group(entered: bool, mode: GameMode, training: i32, was: i32) -> Option<bool> {
    if training == 0 {
        return (was != 0).then_some(false);
    }
    (mode.is_explore_or_combat() && (entered || was == 0)).then_some(true)
}

#[cfg(test)]
mod tests;
