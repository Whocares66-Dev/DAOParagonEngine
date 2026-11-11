//! The save module's tests of the quick bars' load and capture (`CreatureAbilities::LoadQuickbars` 0x0062C3D0, `SaveQuickbars`
//! 0x0062B1E0).

use super::savegame::restore_quickbars;
use daolib_sys::save::SavedCreature;
use paragon_core::World;

/// An element with ability 0 makes no entry but its index counts (0x0062C486), and a slot's template is kept
/// lowercased with its tag, the tag empty or not.
#[test]
fn a_quick_slot_of_ability_0_is_skipped_and_the_template_lowercased() {
    let mut world = World::default();
    let hero = world.hero();
    let slot = |ability, template: &str| daolib_sys::save::Quickslot {
        ability,
        number: None,
        bar: 1,
        template: template.into(),
        ..Default::default()
    };
    let saved = SavedCreature {
        has_quickbar: true,
        quickslots: vec![slot(0, ""), slot(6, "GEN_IM_Pot")],
        ..Default::default()
    };
    restore_quickbars(&mut world, hero, &saved);
    let bar = &world.interface.quickbars[&hero];
    assert_eq!(bar.slots.len(), 1);
    assert_eq!(
        bar.slots[&(1, 1)].template,
        "gen_im_pot",
        "keyed by its index, the skipped one's counted"
    );
}

/// A slot saved without a number (DAOLib #248) is keyed by its index in its bar's list, as the load 0x0062C3D0 keys
/// it, the first of two equal keys kept; it is written back without one, and a slot made after has its number.
#[test]
fn a_quick_slot_without_a_number_takes_its_place_in_the_list() {
    let mut world = World::default();
    let hero = world.hero();
    let slot = |number, ability| daolib_sys::save::Quickslot {
        ability,
        number,
        bar: 2,
        ..Default::default()
    };
    let saved = SavedCreature {
        has_quickbar: true,
        current_quickbar: 2,
        quickslots: vec![slot(None, 5), slot(Some(0), 6), slot(None, 7), slot(Some(9), 8)],
        ..Default::default()
    };
    restore_quickbars(&mut world, hero, &saved);
    let bar = &world.interface.quickbars[&hero];
    let of = |n| bar.slots.get(&(2, n)).map(|s| s.ability);
    assert_eq!(of(0), Some(5), "the first of a key is kept");
    assert_eq!(of(2), Some(7), "its index in the list, numbered or not");
    assert_eq!(of(9), Some(8));
    assert_eq!(bar.slots.len(), 3);
    world
        .interface
        .quickbars
        .get_mut(&hero)
        .unwrap()
        .slots
        .insert((2, 4), paragon_core::QuickSlot::ability(10));
    let written: Vec<_> = crate::save::capture::quickslots_of(&world, hero)
        .into_iter()
        .map(|q| (q.ability, q.number))
        .collect();
    assert_eq!(written, [(5, Some(0)), (7, Some(2)), (10, Some(4)), (8, Some(9))]);
}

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
