//! Stored in a chest and restored: the party's backpack and a follower's equipment put into a placeable, each noted
//! with who stored it, and put back where it was.

use super::*;
use crate::scripting::commands::names::{
    RESTORE_FOLLOWER_INVENTORY, RESTORE_PARTY_INVENTORY, STORE_FOLLOWER_INVENTORY, STORE_PARTY_INVENTORY,
};

/// When StorePartyInventory is run with a placeable, the item script commands shall immediately move the party's
/// backpack into it, noting each item as the party's and overwriting an older note. [`StorePartyInventory` 0x00638D10
/// at 0x00638E52, 0x00638DE6..0x00638DFC]
#[test]
fn store_party_inventory_moves_the_backpack_and_notes_each_item() {
    let mut p = party_scene();
    let old = StoredItem {
        owner: p.chest,
        slot: 9,
        weapon_set: 9,
    };
    p.g.w.party_state_mut().stored_items.insert(p.sword, old);
    p.g.call(p.hero, STORE_PARTY_INVENTORY, &[O(p.chest)]);
    assert_eq!(sorted(held(&p.g, p.chest)), sorted(vec![p.sword, p.shield]));
    assert!(p.g.w.backpack(p.g.w.party()).iter().all(|i| *i == p.plot));
    let partys = StoredItem {
        owner: p.g.w.party(),
        slot: 0,
        weapon_set: 0,
    };
    assert_eq!(
        (note(&p.g, p.sword), note(&p.g, p.shield)),
        (Some(partys), Some(partys))
    );
    assert_eq!(p.g.w.party_state().stored_items.len(), 2);
}

/// When StorePartyInventory is run, the item script commands shall immediately leave the party's plot items and every
/// worn item where they are, unnoted. [`StorePartyInventory` 0x00638D10: it walks the Backpack alone;
/// `Inventory::FindLocationFor` 0x0073F710]
#[test]
fn store_party_inventory_leaves_plot_items_and_what_is_worn() {
    let mut p = party_scene();
    p.g.call(p.hero, STORE_PARTY_INVENTORY, &[O(p.chest)]);
    assert!(!held(&p.g, p.chest).contains(&p.plot));
    assert_eq!(p.g.w.backpack(p.g.w.party()).to_vec(), [p.plot]);
    assert_eq!(p.g.slot(p.hero, BOOTS), Some(p.boots));
    assert!(note(&p.g, p.plot).is_none() && note(&p.g, p.boots).is_none());
}

/// StorePartyInventory (0x00638D10) and StoreFollowerInventory (0x00638EB0)
/// enable interaction with the destination even if nothing was stored.
#[test]
fn storing_an_empty_inventory_enables_the_placeable() {
    for command in [STORE_PARTY_INVENTORY, STORE_FOLLOWER_INVENTORY] {
        let mut g = Bench::new();
        let chest = g.chest();
        g.w.standing_mut(chest).unwrap().interaction.interactive = false;
        if command == STORE_PARTY_INVENTORY {
            let hero = g.w.hero();
            g.call(hero, command, &[O(chest)]);
        } else {
            let c = g.stranger();
            g.call(c, command, &[O(c), O(chest)]);
        }
        assert!(
            g.w.standing(chest).unwrap().interaction.interactive,
            "command {command}"
        );
        assert!(held(&g, chest).is_empty());
    }
}

/// If StorePartyInventory is given what is no placeable, then the item script commands shall immediately store and note
/// nothing and push nothing. [`ScriptCommand::STOREPARTYINVENTORY` 0x00665CF0 at 0x00665D35, 0x00665D43;
/// `GetPlaceableById` 0x005D5B40]
#[test]
fn store_party_inventory_given_no_placeable_does_nothing() {
    let mut p = party_scene();
    let other = p.g.stranger();
    let shop = p.g.w.add(ObjectType::Store, "shop", "shop", p.g.area, Vec3::ZERO);
    for target in [other, p.sword, shop, OBJECT_INVALID] {
        assert!(p.g.call(p.hero, STORE_PARTY_INVENTORY, &[O(target)]).is_empty());
    }
    assert_eq!(
        sorted(p.g.w.backpack(p.g.w.party()).to_vec()),
        sorted(vec![p.sword, p.shield, p.plot])
    );
    assert!(p.g.w.party_state().stored_items.is_empty());
    assert!(p.g.w.standing(other).unwrap().interaction.interactive);
}

/// When StoreFollowerInventory is run with a creature and a placeable, the item script commands shall immediately move
/// the creature's equipment of every set into the placeable, noting each. [`StoreFollowerInventory` 0x00638EB0 at
/// 0x00639017, 0x00638F9E..0x00638FC1; `EquipmentItemIteratorImpl` 0x00797510]
#[test]
fn store_follower_inventory_moves_every_sets_equipment_and_notes_each() {
    let mut f = follower_scene();
    assert!(
        f.g.call(f.c, STORE_FOLLOWER_INVENTORY, &[O(f.c), O(f.chest)])
            .is_empty()
    );
    assert_eq!(sorted(held(&f.g, f.chest)), sorted(vec![f.worn, f.stored]));
    let o = f.g.w.holdings(f.c).unwrap();
    assert!(o.equipped.is_empty() && o.weapon_sets.is_empty());
    let live = note(&f.g, f.worn).unwrap();
    assert_eq!((live.owner, live.slot, live.weapon_set), (f.c, MAIN as u32, u32::MAX));
    let other = note(&f.g, f.stored).unwrap();
    assert_eq!(
        (other.owner, other.slot, other.weapon_set),
        (f.c, OFF_HAND as u32, STORED_SET as u32)
    );
    assert_eq!(f.g.w.party_state().stored_items.len(), 2);
    assert_eq!(f.g.w.backpack(f.c).to_vec(), [f.carried]);
    assert!(note(&f.g, f.carried).is_none());
}

/// If StoreFollowerInventory is given its follower and placeable the other way round, or a store, or what is no
/// creature, then the item script commands shall immediately store nothing and push nothing.
/// [`ScriptCommand::STOREFOLLOWERINVENTORY` 0x00665D50 at 0x00665DAF, 0x00665DC1, 0x00665DCC, 0x00665DD0]
#[test]
fn store_follower_inventory_given_the_wrong_objects_stores_nothing() {
    let mut f = follower_scene();
    let shop = f.g.w.add(ObjectType::Store, "shop", "shop", f.g.area, Vec3::ZERO);
    let other = f.g.stranger();
    for (a, b) in [(f.chest, f.c), (f.chest, f.chest), (f.c, shop), (other, f.c)] {
        assert!(f.g.call(f.c, STORE_FOLLOWER_INVENTORY, &[O(a), O(b)]).is_empty());
    }
    assert_eq!(f.g.slot(f.c, MAIN), Some(f.worn));
    assert!(held(&f.g, f.chest).is_empty() && held(&f.g, shop).is_empty());
    assert!(f.g.w.party_state().stored_items.is_empty());
}

/// When RestorePartyInventory is run with a placeable, the item script commands shall immediately move the items noted
/// as the party's back into its backpack, forgetting each note. [`RestorePartyInventory` 0x00639070 at 0x0063914C,
/// 0x0063919A, 0x00639232; `CCPlaceable::OnItemRemoved` 0x0074FC60]
#[test]
fn restore_party_inventory_returns_the_partys_noted_items_only() {
    let mut p = party_scene();
    let follower = p.g.stranger();
    p.g.call(p.hero, STORE_PARTY_INVENTORY, &[O(p.chest)]);
    let added = p.g.loose("robe");
    p.g.with(|f| crate::game::items::inventory::add_item(&mut f.game, added, p.chest));
    let theirs = p.g.loose("boots");
    p.g.with(|f| crate::game::items::inventory::add_item(&mut f.game, theirs, p.chest));
    let theirs_note = StoredItem {
        owner: follower,
        slot: 0,
        weapon_set: 0,
    };
    p.g.w.party_state_mut().stored_items.insert(theirs, theirs_note);
    p.g.call(p.hero, RESTORE_PARTY_INVENTORY, &[O(p.chest)]);
    let party = p.g.w.party();
    assert!(p.g.w.backpack(party).contains(&p.sword) && p.g.w.backpack(party).contains(&p.shield));
    assert_eq!(sorted(held(&p.g, p.chest)), sorted(vec![added, theirs]));
    assert!(note(&p.g, p.sword).is_none() && note(&p.g, added).is_none());
    assert_eq!(note(&p.g, theirs), Some(theirs_note));
}

/// If RestorePartyInventory is given what is no placeable, then the item script commands shall immediately restore
/// nothing, a store's noted item staying with its note. [`ScriptCommand::RESTOREPARTYINVENTORY` 0x00665DF0 at
/// 0x00665E39, 0x00665E43]
#[test]
fn restore_party_inventory_given_a_store_restores_nothing() {
    let mut g = Bench::new();
    let (hero, shop) = (
        g.w.hero(),
        g.w.add(ObjectType::Store, "shop", "shop", g.area, Vec3::ZERO),
    );
    let sword = g.loose("sword");
    g.with(|f| crate::game::items::inventory::add_item(&mut f.game, sword, shop));
    let party = g.w.party();
    g.w.party_state_mut().stored_items.insert(
        sword,
        StoredItem {
            owner: party,
            slot: 0,
            weapon_set: 0,
        },
    );
    assert!(g.call(hero, RESTORE_PARTY_INVENTORY, &[O(shop)]).is_empty());
    assert!(held(&g, shop).contains(&sword) && g.w.backpack(party).is_empty());
    assert!(note(&g, sword).is_some());
}

/// Unequipping the bow destroys its default ammunition. It cannot become a chest item.
#[test]
fn reclaiming_a_bow_replaces_its_default_ammunition() {
    let mut g = Bench::new();
    let (c, chest) = (g.stranger(), g.chest());
    let bow = g.give(c, "bow", 1);
    assert!(g.equip_item(c, bow, MAIN, -1));
    let old = g.slot(c, AMMO).unwrap();
    assert!(g.is_made(old));

    g.call(c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert!(g.gone(old));
    assert_eq!(held(&g, chest), [bow]);
    assert!(note(&g, old).is_none());
    g.call(c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    let ammo = g.slot(c, AMMO).unwrap();
    assert_ne!(ammo, old);
    assert!(g.is_made(ammo) && !g.gone(ammo));
}

/// The Fort removes both weapon sets to one chest per character.
#[test]
fn restore_follower_inventory_keeps_matching_arrows_on_both_bows() {
    for active in [1, 0] {
        let mut g = Bench::new();
        let (c, chest) = (g.stranger(), g.chest());
        let [first, second] = [(0, 40), (1, 50)].map(|(set, count)| {
            g.switch_to(c, set);
            let bow = g.give(c, "bow", 1);
            assert!(g.equip_item(c, bow, MAIN, -1));
            let arrows = g.give(c, "arrows", count);
            assert!(g.equip_item(c, arrows, AMMO, -1));
            (bow, arrows)
        });
        assert_eq!(g.slot(c, AMMO), Some(second.1));
        assert_eq!(g.stowed(c, 0, AMMO), Some(first.1));

        g.call(c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
        assert_eq!((g.stack(first.1), g.stack(second.1)), (40, 50));
        g.switch_to(c, active);
        g.call(c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
        assert_eq!(g.slot(c, MAIN), Some(second.0));
        assert_eq!(g.slot(c, AMMO), Some(second.1));
        assert_eq!(g.stowed(c, 1 - active, MAIN), Some(first.0));
        assert_eq!(g.stowed(c, 1 - active, AMMO), Some(first.1));
        assert_eq!((g.stack(first.1), g.stack(second.1)), (40, 50));
        assert!(g.w.party_state().stored_items.is_empty());
    }
}

/// When RestoreFollowerInventory is run with a creature and a placeable, the item script commands shall immediately put
/// each item noted with that creature back in its slot and set, forgetting the note. [`RestoreFollowerInventory`
/// 0x00639290 at 0x006393D4, 0x006394C8; `MoveItemTo` 0x00762990]
#[test]
fn restore_follower_inventory_puts_each_noted_item_back_in_its_slot_and_set() {
    let mut f = follower_scene();
    f.g.call(f.c, STORE_FOLLOWER_INVENTORY, &[O(f.c), O(f.chest)]);
    let added = f.g.loose("robe");
    f.g.with(|g| crate::game::items::inventory::add_item(&mut g.game, added, f.chest));
    let party = f.g.w.party();
    let partys = StoredItem {
        owner: party,
        slot: 0,
        weapon_set: 0,
    };
    let theirs = f.g.loose("boots");
    f.g.with(|g| crate::game::items::inventory::add_item(&mut g.game, theirs, f.chest));
    f.g.w.party_state_mut().stored_items.insert(theirs, partys);
    assert!(
        f.g.call(f.c, RESTORE_FOLLOWER_INVENTORY, &[O(f.c), O(f.chest)])
            .is_empty()
    );
    let o = f.g.w.holdings(f.c).unwrap();
    assert_eq!(o.equipped.get(&MAIN), Some(&f.worn));
    assert_eq!(o.weapon_sets.get(&(STORED_SET, OFF_HAND)), Some(&f.stored));
    assert_eq!(sorted(held(&f.g, f.chest)), sorted(vec![added, theirs]));
    let notes_left = f.g.w.party_state().stored_items.len();
    assert_eq!(notes_left, 1, "the stored items' notes are forgotten");
    assert_eq!(note(&f.g, theirs), Some(partys));
}

/// When RestoreFollowerInventory is run, the item script commands shall immediately put back an item its slot would
/// refuse, the flag 0x100 lifting the room and use tests. [`RestoreFollowerInventory` 0x00639290 at
/// 0x00639423..0x00639431; `CanAddChecked` 0x007611A0]
#[test]
fn restore_follower_inventory_puts_back_an_item_the_slot_would_refuse() {
    let mut g = Bench::new();
    let (c, chest) = (g.stranger(), g.chest());
    let boots = g.loose("boots");
    assert!(g.equip_item(c, boots, BOOTS, -1));
    g.call(c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    g.data(boots).damaged = 1;
    g.w.inventory_flags_mut().0 = NO_ALERT;
    g.call(c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert_eq!(
        g.slot(c, BOOTS),
        Some(boots),
        "worn though a damaged item cannot be used"
    );
}

/// If RestoreFollowerInventory is given its follower and placeable the other way round, a store or no creature, then
/// the item script commands shall immediately restore nothing and push nothing.
/// [`ScriptCommand::RESTOREFOLLOWERINVENTORY` 0x00665E50 at 0x00665EAF, 0x00665EC1, 0x00665ECC, 0x00665ED0]
#[test]
fn restore_follower_inventory_given_the_wrong_objects_restores_nothing() {
    let mut f = follower_scene();
    f.g.call(f.c, STORE_FOLLOWER_INVENTORY, &[O(f.c), O(f.chest)]);
    let shop = f.g.w.add(ObjectType::Store, "shop", "shop", f.g.area, Vec3::ZERO);
    for (a, b) in [(f.chest, f.c), (f.chest, f.chest), (f.c, shop)] {
        assert!(f.g.call(f.c, RESTORE_FOLLOWER_INVENTORY, &[O(a), O(b)]).is_empty());
    }
    assert!(held(&f.g, f.chest).contains(&f.worn));
    assert!(f.g.w.holdings(f.c).unwrap().equipped.is_empty());
    assert!(note(&f.g, f.worn).is_some());
}

/// The equipment iterator records live slots with set -1 (0x007972B0), so switching weapon sets while
/// stripped must not send armour to a stowed set, which has no armour slots.
#[test]
fn restore_follower_inventory_after_switching_sets_keeps_the_followers_boots() {
    for older_save in [false, true] {
        let mut g = Bench::new();
        let (c, chest) = (g.stranger(), g.chest());
        let boots = g.loose("boots");
        assert!(g.equip_item(c, boots, BOOTS, -1));
        g.call(c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
        assert_eq!(note(&g, boots).unwrap().weapon_set, u32::MAX);
        if older_save {
            // Earlier Paragon Fort saves recorded the active set even for armour.
            g.w.party_state_mut().stored_items.get_mut(&boots).unwrap().weapon_set = 0;
        }
        g.switch_to(c, STORED_SET);
        g.call(c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
        assert_eq!(g.slot(c, BOOTS), Some(boots));
        assert_eq!(g.data(boots).owner, c);
        assert!(held(&g, chest).is_empty() && note(&g, boots).is_none());
    }
}
