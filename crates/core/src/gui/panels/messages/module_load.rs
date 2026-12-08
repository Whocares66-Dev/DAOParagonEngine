/// The start menu's movie (the wide string at 0x00AF5964, which `GUIStartMenu`'s constructor 0x0072E910 gives its scene
/// as the movie, at 0x0072E93F): the sender `GuiFSCommand::LoadModule` asks the add-in of (0x0051B95F).
pub const START_MENU_MOVIE: &str = "startmenu2";

/// The base campaign's module (the wide string at 0x00AF5948, which the modules' listing 0x005DCD00 skips, at
/// 0x005DCE38): the module `GuiFSCommand::LoadModule` asks the add-in of (0x0051B97D).
pub const SINGLE_PLAYER_MODULE: &str = "single player";

/// The add-in whose being enabled sends the start menu's New Game to the campaigns' screen (the wide string at
/// 0x00AF592C, asked of `AddInsManager::IsEnabled` at 0x0051B9BA).
pub const CAMPAIGN_ADD_IN: &str = "DAO_PRC_EP_1";

/// The screen pushed in place of the load (the wide string at 0x00AF591C, the `PushGUIScreenMessage`'s name at
/// 0x0051B9EC).
pub const NEW_GAME_SCREEN: &str = "NewGame";

/// What a movie's `LoadModule` command comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadModuleStep {
    /// A `PushGUIScreenMessage` of this name is sent (0x0051BA27) and no module is loaded.
    PushGuiScreen(&'static str),
    /// The module of this name is loaded (`CClientExoApp::LoadModule` 0x005D95C0, at 0x0051BB15).
    Load(String),
}

/// `GuiFSCommand::LoadModule` (0x0051B8D0), a movie's `LoadModule <module>`: `movie` is the command's first argument
/// and `module` its second. The start menu's movie ([`START_MENU_MOVIE`], without case, 0x0051B970) asking for the base
/// campaign ([`SINGLE_PLAYER_MODULE`], without case, 0x0051B989) while [`CAMPAIGN_ADD_IN`] is enabled (`enabled`:
/// `AddInsManager::IsEnabled` 0x005EF260, asked only then, 0x0051B9BA) pushes [`NEW_GAME_SCREEN`] and loads nothing
/// (the jump at 0x0051BA78 passes the load). Every other command loads the module as it was named (0x0051BAFE).
///
/// The first argument is what the command's movie view answers from its virtual at +0xAC
/// (`ScaleformManager::DispatchFSCommand` 0x00510980, the call at 0x0051098F), handed on unchanged to the command's
/// function (`GuiCommands::DispatchFSCommand` 0x0051F5F0, the call at 0x0051F637), which copies it as a wide string
/// (0x0051B95A) and compares it with the movie's name the start menu's scene is made with: the movie's name.
///
/// Not kept: the online telemetry ('GAME' 0x47414D45, 'POCM' 0x4D434F50 and the module, `ForScript_SendOnlineTelemetry`
/// 0x0047D4D0 at 0x0051BAC0), sent before the load for the start menu's movie and for the movie named at 0x00AF5904
/// (0x0051BA86), which goes to the online service and leaves nothing in the game. The cases of a null argument or no
/// game (0x0051B922 to 0x0051B937), which go straight to the load, are not a movie's command's: it always has both.
pub fn load_module(movie: &str, module: &str, enabled: impl FnOnce(&str) -> bool) -> LoadModuleStep {
    if movie.eq_ignore_ascii_case(START_MENU_MOVIE)
        && module.eq_ignore_ascii_case(SINGLE_PLAYER_MODULE)
        && enabled(CAMPAIGN_ADD_IN)
    {
        LoadModuleStep::PushGuiScreen(NEW_GAME_SCREEN)
    } else {
        LoadModuleStep::Load(module.to_owned())
    }
}

#[cfg(test)]
mod tests;
