//! HUD visibility and bar fills.

use crate::gui::GameMode;

/// What `DragonAgeGUISystem::OnGameModeChanged` (0x0060BC60) does with the HUD's seven scenes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hud {
    /// All seven up (`ShowHud`, slot 0x6C): explore and combat.
    #[default]
    Up,
    /// NavBar, ArmyControl, Minimap, Portraits and Quickbar shown, FloatyLayer and Notifications hidden: the GUI mode
    /// over a full-screen panel or a box, creation over a panel, a save's load.
    Panel,
    /// All seven down (`HideHud` 0x00606D50 or `CloseHud` 0x00606CF0).
    Down,
}

/// The load kind whose loading mode keeps the HUD over it: the loading object's slot 0x34 compared with 3 (`CMP AX,
/// 0x3` at 0x0060BCDA in `OnGameModeChanged` 0x0060BC60).
pub const LOADING_KIND_HUD_KEPT: i32 = 3;

/// What `DragonAgeGUISystem::OnGameModeChanged` (0x0060BC60) does with the HUD. Explore and combat show it; the GUI
/// mode and creation keep it over one of the twelve panels (`IsFullScreenPanelShown` 0x00606DB0), as does the GUI mode
/// with a box up (+0x1FA) and a save's load (the loading mode's state 3), with the floaty layer and the alerts hidden;
/// the GUI mode with neither hides it (`HideHud` 0x00606D50), any other mode closes it (`CloseHud` 0x00606CF0).
pub fn hud_on_mode(mode: GameMode, panel: bool, popup: bool, loading_kind: i32) -> Hud {
    match mode {
        GameMode::Explore | GameMode::Combat => Hud::Up,
        GameMode::Gui | GameMode::CharGen if panel => Hud::Panel,
        GameMode::Gui if popup => Hud::Panel,
        GameMode::Loading if loading_kind == LOADING_KIND_HUD_KEPT => Hud::Panel,
        _ => Hud::Down,
    }
}

/// Whether the mode switch's down HUD was closed, not hidden: the GUI mode with neither a panel nor a box hides it
/// (`HideHud`), any other mode closes it (`CloseHud` 0x00606CF0, `CloseScene` of each of the seven by slot 0x38: their
/// movies are dropped).
pub fn hud_closed_on_mode(mode: GameMode, hud: Hud) -> bool {
    hud == Hud::Down && mode != GameMode::Gui
}

/// The fraction of the HUD's bars (the app's ui/hud.rs): `current / total`, 0 where the total is not above 0, within 0
/// and 1.
pub fn fill_of(current: f32, total: f32) -> f32 {
    if total > 0.0 {
        (current / total).clamp(0.0, 1.0)
    } else {
        0.0
    }
}
