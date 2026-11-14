//! The save module's test of the party's settings' load (`CCParty::Load` 0x00637D50).

use paragon_core::World;

/// `CCParty::Load` (0x00637D50) applies AutoLevelDefault, QuickbarLocked, HoldPositions and RunInDriveMode only where the save
/// has the field: an absent one leaves the party's value, a present one (even false) sets it.
#[test]
fn party_load_applies_a_flag_only_where_the_save_has_it() {
    let mut world = World::default();
    world.party_state.hold = true;
    world.party_state.run = true;
    world.party_state.quickbar_locked = true;
    let saved = daolib_sys::save::SavedParty {
        hold_positions: Some(false),
        run_in_drive_mode: None,
        quickbar_locked: None,
        auto_level_default: Some(true),
        ..Default::default()
    };
    super::savegame::restore_party_settings(&mut world, &saved);
    assert!(!world.party_state.hold, "present and false sets it");
    assert!(world.party_state.run, "absent leaves the party's value");
    assert!(world.party_state.quickbar_locked, "absent leaves the party's value");
    assert!(world.party_state.auto_level_default, "present and true sets it");
}
