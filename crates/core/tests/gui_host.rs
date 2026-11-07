//! The contracts of the GUI host's frame that the core holds, through core's public API.

use paragon_core::GameMode;

/// CClientExoApp::UpdateGUI 0x005D5460: the branch at 0x005D5492 (the mode controller's current mode, +0x78, is 9: GM_LOADING)
/// skips the floaty layer's pass; every other mode runs it. (0x005D548C, no mode controller, is a core that always has one.)
#[test]
fn update_gui_0x005d5460() {
    assert_eq!(GameMode::Loading as i32, 9);
    assert!(!GameMode::Loading.floaty_layer_updates());
    for mode in [
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::Pregame,
        GameMode::Movie,
        GameMode::CharGen,
        GameMode::PartyPicker,
    ] {
        assert!(mode.floaty_layer_updates(), "{mode:?}");
    }
}
