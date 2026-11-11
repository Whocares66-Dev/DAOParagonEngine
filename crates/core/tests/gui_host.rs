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

/// GUI::CopyEquipmentToPaperCreature 0x007B8950: the row list DuplicateAttachedEffects copies the hero's attached effects by
/// holds the ShowInPaperdoll rows and, for appearance 0x1C, row 10; the figure wears only what the hero holds.
#[test]
fn copy_equipment_to_paper_creature_0x007b8950() {
    use paragon_core::paperdoll_effect_rows;
    assert_eq!(paperdoll_effect_rows(&[3006, 1087], |r| r == 1087, 1), vec![1087]);
    assert_eq!(paperdoll_effect_rows(&[1087], |_| true, 0x1C), vec![1087]);
    assert_eq!(paperdoll_effect_rows(&[1087, 10], |r| r == 1087, 0x1C), vec![1087, 10]);
    assert!(paperdoll_effect_rows(&[], |_| true, 0x1C).is_empty());
}

/// `CCCreature::UpdateMapIconPosition` 0x006A9480 at 0x006A9535: unpaused, the icon's speed is d/10 + 5 * (d/10) = 0.6 d.
#[test]
fn update_map_icon_position_0x006a9480_unpaused_speed_is_point_six_per_metre() {
    let mut shown = Some((0.0, 0.0));
    let (x, _) = paragon_core::panels::map::update_map_icon_position(&mut shown, (2.0, 0.0), 0.5, false);
    // t = speed * dt / d = 1.2 * 0.5 / 2.
    assert!((x - 0.6).abs() < 1e-4);
}

/// GUI::DragonAgeGUISystem::HideHud 0x00606D50 hides the HUD's seven scenes (their movies kept) and CloseHud 0x00606CF0 closes
/// them (slot 0x38, their movies dropped): the two are different states, and each takes the five main scenes down.
#[test]
fn hide_hud_0x00606d50_and_close_hud_0x00606cf0_are_two_ways_down() {
    use paragon_core::interface::views::Hud;
    assert_ne!(Hud::Down, Hud::Closed);
    assert!(Hud::Down.is_down() && Hud::Closed.is_down());
    assert!(!Hud::Up.is_down() && !Hud::Panel.is_down());
}
