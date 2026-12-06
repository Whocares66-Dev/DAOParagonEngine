//! The save module's test of the party's settings' load (`CCParty::Load` 0x00637D50).

use paragon_core::world::World;

/// `CCParty::Load` (0x00637D50) applies AutoLevelDefault, QuickbarLocked, HoldPositions and RunInDriveMode only where the save
/// has the field: an absent one leaves the party's value, a present one (even false) sets it.
#[test]
fn party_load_applies_a_flag_only_where_the_save_has_it() {
    let mut world = World::default();
    world.party_state_mut().hold = true;
    world.party_state_mut().run = true;
    world.party_state_mut().quickbar_locked = true;
    let saved = daolib_sys::save::SavedParty {
        hold_positions: Some(false),
        run_in_drive_mode: None,
        quickbar_locked: None,
        auto_level_default: Some(true),
        ..Default::default()
    };
    super::savegame::world_restore::restore_party_settings(&mut world, &saved);
    assert!(!world.party_state().hold, "present and false sets it");
    assert!(world.party_state().run, "absent leaves the party's value");
    assert!(world.party_state().quickbar_locked, "absent leaves the party's value");
    assert!(world.party_state().auto_level_default, "present and true sets it");
}

/// 0x006380CD-0x006380FD: RunInDriveMode present sets the party's run flag either way; the other three flags present and false
/// clear what the party had.
#[test]
fn ccparty_load_0x00637d50_a_present_run_flag_sets_the_party_either_way() {
    let mut world = World::default();
    world.party_state_mut().run = true;
    world.party_state_mut().hold = true;
    world.party_state_mut().quickbar_locked = true;
    world.party_state_mut().auto_level_default = true;
    let saved = daolib_sys::save::SavedParty {
        run_in_drive_mode: Some(false),
        hold_positions: Some(false),
        quickbar_locked: Some(false),
        auto_level_default: Some(false),
        ..Default::default()
    };
    super::savegame::world_restore::restore_party_settings(&mut world, &saved);
    assert!(!world.party_state().run);
    assert!(!world.party_state().hold);
    assert!(!world.party_state().quickbar_locked);
    assert!(!world.party_state().auto_level_default);
    let saved = daolib_sys::save::SavedParty {
        run_in_drive_mode: Some(true),
        ..Default::default()
    };
    super::savegame::world_restore::restore_party_settings(&mut world, &saved);
    assert!(world.party_state().run);
}

/// 0x00638159-0x00638182: the picker's status is set from the save with no presence test, whatever the party had.
#[test]
fn ccparty_load_0x00637d50_the_pickers_status_is_always_taken() {
    let mut world = World::default();
    for status in [0, 1, 2] {
        world.interface_mut().party_picker = 5;
        let saved = daolib_sys::save::SavedParty {
            picker_gui_status: status,
            ..Default::default()
        };
        super::savegame::world_restore::restore_party_settings(&mut world, &saved);
        assert_eq!(world.interface().party_picker, status);
    }
}

/// 0x006383F6-0x0063847E: each stored-item record goes into the map under its item (`operator[]`), a record of an item already
/// there replacing its owner, slot and weapon set; the others stay.
#[test]
fn ccparty_load_0x00637d50_a_stored_item_record_is_put_or_replaced() {
    let mut world = World::default();
    let old = paragon_core::game::party::stored_items::StoredItem {
        owner: 1,
        slot: 2,
        weapon_set: 0,
    };
    world.party_state_mut().stored_items.insert(10, old);
    world.party_state_mut().stored_items.insert(11, old);
    let record = |item, owner, slot, weapon_set| daolib_sys::save::SavedStoredItem {
        item,
        owner,
        slot,
        weapon_set,
    };
    let saved = daolib_sys::save::SavedParty {
        stored_items: vec![record(10, 7, 3, 1), record(12, 8, 4, 0)],
        ..Default::default()
    };
    super::savegame::world_restore::restore_party_settings(&mut world, &saved);
    let at = |item| world.party_state().stored_items.get(&item).copied();
    assert_eq!(
        at(10),
        Some(paragon_core::game::party::stored_items::StoredItem {
            owner: 7,
            slot: 3,
            weapon_set: 1
        })
    );
    assert_eq!(at(11), Some(old));
    assert_eq!(
        at(12),
        Some(paragon_core::game::party::stored_items::StoredItem {
            owner: 8,
            slot: 4,
            weapon_set: 0
        })
    );
}

/// 0x006384D0-0x0063851C: each id of the newly-acquired list that `GetItemById` finds is marked NewlyAcquired; an id with no
/// item, or one of an object that is no item, is passed over, and an item not listed keeps its mark off.
#[test]
fn ccparty_load_0x00637d50_marks_the_listed_items_newly_acquired() {
    use paragon_core::game::items::ItemData;
    use paragon_core::game::items::ItemTemplate;
    use paragon_core::math::Vec3;
    use paragon_core::world::state::object::ObjectType;
    let mut world = World::default();
    let module = world.module();
    let item = |w: &mut World| {
        let i = w.add(ObjectType::Item, "i", "i", module, Vec3::ZERO);
        w.insert_part(i, ItemData::of(&ItemTemplate::default()));
        i
    };
    let (listed, unlisted) = (item(&mut world), item(&mut world));
    let creature = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    let saved = daolib_sys::save::SavedParty {
        new_items: vec![listed, creature, 0x7fff_0000],
        ..Default::default()
    };
    super::savegame::world_restore::restore_party_settings(&mut world, &saved);
    let marked = |w: &World, i: u32| w.item(i).unwrap().newly_acquired;
    assert!(marked(&world, listed));
    assert!(!marked(&world, unlisted));
    assert!(world.item(creature).is_none());
}
