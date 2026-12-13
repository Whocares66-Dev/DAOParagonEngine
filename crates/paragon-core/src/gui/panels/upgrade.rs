//! The item upgrade screen's data (#222): what `GUIItemUpgrade` and the items' rune slots answer in the data tree while
//! the scene is up, and the screen's own copy changed as a rune goes in or out. The scene's reading is at the head of
//! the app's ui/upgrade.rs, which opens it and takes its messages into the world.

use super::openers::{index, join_comma, with_parts};
use crate::gui::full_screen::Screen;
use crate::gui::tree::{ItemView, Tree};

/// What the screen reads beyond the members: the party's backpack in its own order (`Party.Backpack`), and the items of
/// the members' other weapon sets with their owners (`GUIItemUpgrade.InactiveWeaponSet*`).
#[derive(Clone, Debug, Default)]
pub struct UpgradeView {
    pub backpack: Vec<ItemView>,
    pub inactive: Vec<(ItemView, u32)>,
}

/// `GUI::GUIItemUpgrade::OnShow` (0x00730280): `GUIItemUpgrade.InactiveWeaponSetItems` and `.InactiveWeaponSetOwners`
/// as the show fills them, each item with its owner at the same index. Both start empty (0x007302B6, 0x007302BE) and
/// stay so with no party (`GetParty` null, 0x007302D0). Each creature of the party's pool (+0x244), in its order,
/// appends its stored items (`Equipment::GetStoredItemIds` 0x00798190: every item of every `EquipmentSet`, set by set,
/// slot by slot, with no test of the active set), and its own id until the owners are as many (0x00730380). The stored
/// items are `weapon_sets`, whole: `SwitchToSet` (0x007977D0) takes the incoming set's items out of its `EquipmentSet`,
/// so the active one's is empty, and `weapon_sets` holds the sets not active only (items/equipment.rs `switch_sets`).
///
/// Left:
/// - the pool's id that is no creature (`GetCreatureById` null, 0x0073033B) and the creature with no `Equipment`
///   (0x0073034E): the party's membership pool gives live creatures only, and every creature has its `weapon_sets`;
/// - the two lists' change notices (the +0x24 calls at 0x00730414 and 0x00730425) and `GUIScene::OnShow` (0x00A55820):
///   the tree is made again each frame and read live, and the screen's show is the tree's own
///   (`up(Screen::ItemUpgrade)`).
pub fn gui_item_upgrade_on_show(world: &crate::world::World) -> Vec<(u32, u32)> {
    if world.get(world.party()).is_none() {
        return Vec::new();
    }
    let mut lists = Vec::new();
    for &owner in world.party_state().membership.pool() {
        let Some(o) = world.holdings(owner) else { continue };
        lists.extend(o.weapon_sets.values().map(|&item| (item, owner))); // CALL 0x00798190, then the loop at 0x00730380
    }
    lists
}

/// The item a token names (`Party.Backpack.<n>`, `Party.{Members,PoolMembers}.<i>.Equipment.<slot>`,
/// `GUI.SelectedChar.Equipment.<slot>`, `GUIItemUpgrade.InactiveWeaponSetItems.<n>`, each perhaps `.RuneSlots.<k>`
/// below) and the rest of the path after it.
pub fn item_at<'a>(tree: &'a Tree, path: &[&str]) -> Option<(&'a ItemView, usize)> {
    let (mut item, mut used) = match path {
        ["Party", "Backpack", n, ..] => (tree.upgrade.as_ref()?.backpack.get(index(n)?)?, 3),
        ["GUIItemUpgrade", "InactiveWeaponSetItems", n, ..] => (&tree.upgrade.as_ref()?.inactive.get(index(n)?)?.0, 3),
        ["Party", list @ ("Members" | "PoolMembers"), i, "Equipment", n, ..] => (
            tree.party_list_member(list, index(i)?)?
                .equipment
                .get(&n.parse().ok()?)?,
            5,
        ),
        ["GUI", "SelectedChar", "Equipment", n, ..] => (tree.screens_member()?.equipment.get(&n.parse().ok()?)?, 4),
        _ => return None,
    };
    while let ["RuneSlots", k, ..] = &path[used..] {
        item = item.runes.get(index(k)?)?.as_ref()?;
        used += 2;
    }
    Some((item, used))
}

/// A path the screen answers while it is up: `Some(answer)`, `None` for one it does not know.
pub fn get(tree: &Tree, path: &str) -> Option<Option<String>> {
    use std::fmt::Write;
    if !tree.up(Screen::ItemUpgrade) {
        return None;
    }
    let view = tree.upgrade.as_ref()?;
    with_parts(path, |parts| {
        match parts {
            // The list's notice (RuneList's observer): its string form.
            ["Party", "Backpack"] => {
                return Some(Some(join_comma(&view.backpack, |out, i| {
                    write!(out, "{}x{}", i.id, i.stack)
                })));
            }
            ["GUIItemUpgrade", "InactiveWeaponSetOwners", n, "ID"] => {
                return Some(view.inactive.get(index(n)?).map(|(_, owner)| owner.to_string()));
            }
            _ => {}
        }
        let (item, used) = item_at(tree, parts)?;
        let rest = &parts[used..];
        Some(if rest.is_empty() {
            Some(item.id.to_string())
        } else {
            item.field(rest)
        })
    })
}

/// How many members a list of the screen has, none for a path it does not know.
pub fn count(tree: &Tree, path: &str) -> Option<usize> {
    if !tree.up(Screen::ItemUpgrade) {
        return None;
    }
    let view = tree.upgrade.as_ref()?;
    with_parts(path, |parts| match parts {
        ["Party", "Backpack"] => Some(view.backpack.len()),
        ["GUIItemUpgrade", "InactiveWeaponSetItems" | "InactiveWeaponSetOwners"] => Some(view.inactive.len()),
        // The equipment's slots, by slot number (the movie asks each of 0 to the count): the highest one held, and one.
        // The movie asks each slot of 0 to the count: any length that covers every slot held lists the same items (the
        // engine's own array is `Equipment`'s slot vector, whose length this is not).
        ["Party", list @ ("Members" | "PoolMembers"), i, "Equipment"] => Some(
            tree.party_list_member(list, index(i)?)
                .and_then(|m| m.equipment.keys().max())
                .map_or(0, |s| usize::try_from(*s + 1).unwrap_or(0)),
        ),
        _ => None,
    })
}

/// The world's attach or detach done: the screen's copy of the item and the backpack changed with it (the rune moved
/// between the backpack and the slot), as the movie lists again at once and the copy is made from the world once a
/// frame.
pub fn view_changed(tree: &mut Tree, message: &str) {
    if !tree.up(Screen::ItemUpgrade) {
        return;
    }
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let mut numbers = args.split_whitespace().filter_map(|a| a.parse::<i64>().ok());
    let (token, source) = if let Some(token) = name.strip_suffix(".AttachRuneToItem") {
        let Some(id) = numbers.next() else { return };
        (token, Some(id))
    } else if let Some(token) = name.strip_suffix(".DetachRuneFromItem") {
        (token, None)
    } else {
        return;
    };
    let Some(slot) = numbers.next().and_then(|n| usize::try_from(n).ok()) else {
        return;
    };
    // Resolve the positional token once, before removing anything from the backpack.
    let Some((target, old)) = with_parts(token, |path| {
        let (item, used) = item_at(tree, path)?;
        (used == path.len()).then_some((item.id, item.runes.get(slot)?.clone()))
    }) else {
        return;
    };
    let Some(view) = tree.upgrade.as_mut() else { return };
    let replacement = match (source, old) {
        (Some(id), None) => {
            let Some(at) = view.backpack.iter().position(|i| i64::from(i.id) == id) else {
                return;
            };
            Some(view.backpack.remove(at))
        }
        (None, Some(rune)) => {
            view.backpack.push(rune);
            None
        }
        _ => return,
    };
    let update = |item: &mut ItemView| {
        if item.id == target
            && let Some(place) = item.runes.get_mut(slot)
        {
            place.clone_from(&replacement);
        }
    };
    view.backpack
        .iter_mut()
        .chain(view.inactive.iter_mut().map(|(i, _)| i))
        .for_each(update);
    tree.creature_views_mut()
        .flat_map(|m| m.equipment.values_mut())
        .for_each(update);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rune(id: u32) -> ItemView {
        ItemView {
            id,
            name: format!("Rune {id}"),
            rune_mask: 3,
            ..Default::default()
        }
    }

    #[test]
    fn attaching_an_earlier_backpack_rune_keeps_the_target_item() {
        for slots in [0, 1] {
            let mut tree = upgrade_tree(Vec::new());
            tree.upgrade.as_mut().unwrap().backpack = vec![
                rune(20),
                ItemView {
                    id: 10,
                    runes: vec![None],
                    ..Default::default()
                },
                ItemView {
                    id: 30,
                    runes: vec![None; slots],
                    ..Default::default()
                },
            ];
            view_changed(&mut tree, "Party.Backpack.1.AttachRuneToItem 20 0");
            let pack = &tree.upgrade.as_ref().unwrap().backpack;
            assert_eq!(pack.iter().map(|i| i.id).collect::<Vec<_>>(), [10, 30]);
            assert_eq!(pack[0].runes[0].as_ref().unwrap().id, 20);
            assert!(pack[1].runes.iter().all(Option::is_none));
        }
    }

    #[test]
    fn camp_pool_equipment_is_enumerated_and_accepts_rune_messages() {
        use crate::gui::tree::Member;
        let mut tree = upgrade_tree(Vec::new());
        tree.in_camp = true;
        tree.members.push(Member {
            id: 4,
            ..Default::default()
        });
        let mut follower = Member {
            id: 5,
            ..Default::default()
        };
        follower.equipment.insert(
            0,
            ItemView {
                id: 10,
                name: "Sword".into(),
                runes: vec![None],
                ..Default::default()
            },
        );
        tree.pool_members = vec![tree.members[0].clone(), follower];
        tree.upgrade.as_mut().unwrap().backpack.push(rune(20));
        let path = "Party.PoolMembers.1.Equipment.0";
        assert_eq!(tree.get(&format!("{path}.Name")).as_deref(), Some("Sword"));
        assert_eq!(tree.count("Party.PoolMembers.1.Equipment"), 1);
        assert_eq!(item_at(&tree, &path.split('.').collect::<Vec<_>>()).unwrap().0.id, 10);
        view_changed(&mut tree, &format!("{path}.AttachRuneToItem 20 0"));
        assert_eq!(tree.get(&format!("{path}.RuneSlots.0")).as_deref(), Some("20"));
        assert_eq!(tree.count("Party.Backpack"), 0);
        view_changed(&mut tree, &format!("{path}.DetachRuneFromItem 0"));
        assert_eq!(tree.get(&format!("{path}.RuneSlots.0")), None);
        assert_eq!(tree.get("Party.Backpack.0").as_deref(), Some("20"));
    }

    #[test]
    fn the_slots_are_read_and_a_rune_moves_at_once() {
        let sword = ItemView {
            id: 10,
            slots: 3,
            runes: vec![None, Some(rune(21))],
            ..Default::default()
        };
        let mut m = crate::gui::tree::Member {
            id: 4,
            ..Default::default()
        };
        m.equipment.insert(0, sword);
        let mut tree = Tree {
            members: vec![m],
            upgrade: Some(UpgradeView {
                backpack: vec![rune(20)],
                inactive: Vec::new(),
            }),
            ..Default::default()
        };
        tree.full_screens.show_and_push(Screen::ItemUpgrade);
        assert_eq!(tree.count("Party.Members.0.Equipment.0.RuneSlots"), 2);
        assert_eq!(tree.get("Party.Members.0.Equipment.0.RuneSlots.0"), None);
        assert_eq!(tree.get("Party.Members.0.Equipment.0.RuneSlots.1"), Some("21".into()));
        assert_eq!(
            tree.get("Party.Members.0.Equipment.0.RuneSlots.1.Name"),
            Some("Rune 21".into())
        );
        assert_eq!(tree.get("Party.Backpack.0.RuneSlotMask"), Some("3".into()));
        assert_eq!(tree.count("Party.Backpack"), 1);
        assert_eq!(tree.count("Party.Members.0.Equipment"), 1);
        view_changed(
            &mut tree,
            "Party.Members.0.Equipment.0.AttachRuneToItem ignored 20 ignored 0 99",
        );
        assert_eq!(tree.count("Party.Backpack"), 0);
        assert_eq!(tree.get("Party.Members.0.Equipment.0.RuneSlots.0"), Some("20".into()));
        view_changed(&mut tree, "Party.Members.0.Equipment.0.DetachRuneFromItem 1");
        assert_eq!(tree.count("Party.Backpack"), 1);
        // A filled slot takes no other.
        view_changed(&mut tree, "Party.Members.0.Equipment.0.AttachRuneToItem 21 0");
        assert_eq!(tree.get("Party.Members.0.Equipment.0.RuneSlots.0"), Some("20".into()));
        assert_eq!(tree.count("Party.Backpack"), 1);
    }

    use crate::game::party::membership::ACTIVE;
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::set_follower_state;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;
    use crate::{game::items::SLOT_MAIN, world::World};

    /// A creature of the pool, its follower state given.
    fn follower(w: &mut World, tag: &str, state: i32) -> u32 {
        let area = w.module();
        let o = w.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
        set_follower_state(w, o, state);
        o
    }

    /// An item stored in a creature's weapon set `set` at `slot`.
    fn stored(w: &mut World, owner: u32, set: i32, slot: i32) -> u32 {
        let item = w.add(
            ObjectType::Item,
            "sword",
            "sword",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        w.holdings_mut(owner).unwrap().weapon_sets.insert((set, slot), item);
        item
    }

    /// 0x007302B6 and 0x007302BE: each show starts both lists empty; what a show lists is the world's as it is now,
    /// nothing kept.
    #[test]
    fn gui_item_upgrade_on_show_0x00730280_starts_each_show_empty() {
        let mut w = World::default();
        let a = follower(&mut w, "alistair", ACTIVE);
        let sword = stored(&mut w, a, 1, SLOT_MAIN);
        assert_eq!(gui_item_upgrade_on_show(&w), [(sword, a)]);
        w.holdings_mut(a).unwrap().weapon_sets.clear();
        assert_eq!(gui_item_upgrade_on_show(&w), []);
    }

    /// 0x007302D0: with no party (`GetParty` null) both lists stay empty, whatever the creatures store.
    #[test]
    fn gui_item_upgrade_on_show_0x00730280_lists_nothing_without_a_party() {
        let mut w = World::default();
        let a = follower(&mut w, "alistair", ACTIVE);
        stored(&mut w, a, 1, SLOT_MAIN);
        let party = w.party();
        w.destroy(party);
        assert_eq!(gui_item_upgrade_on_show(&w), []);
    }

    /// The loop 0x0073030A to 0x007303FB: the pool's creatures in the pool's order, each one's items after the ones
    /// before.
    #[test]
    fn gui_item_upgrade_on_show_0x00730280_walks_the_pool_in_its_order() {
        let mut w = World::default();
        let hero = w.hero();
        let a = follower(&mut w, "alistair", ACTIVE);
        let b = follower(&mut w, "leliana", AVAILABLE);
        let from_b = stored(&mut w, b, 1, SLOT_MAIN);
        let from_hero = stored(&mut w, hero, 1, SLOT_MAIN);
        let from_a = stored(&mut w, a, 1, SLOT_MAIN);
        assert_eq!(crate::game::party::membership::pool(&w), [hero, a, b]);
        assert_eq!(
            gui_item_upgrade_on_show(&w),
            [(from_hero, hero), (from_a, a), (from_b, b)]
        );
    }

    /// The pool only (+0x244, 0x007302D6): a creature not of the pool, whatever it stores, adds nothing to either list.
    #[test]
    fn gui_item_upgrade_on_show_0x00730280_lists_only_the_pool() {
        let mut w = World::default();
        let area = w.module();
        let stranger = w.add(ObjectType::Creature, "bandit", "bandit", area, Vec3::ZERO);
        stored(&mut w, stranger, 1, SLOT_MAIN);
        assert_eq!(gui_item_upgrade_on_show(&w), []);
    }

    /// `Equipment::GetStoredItemIds` (0x00798190): every stored item, set by set and slot by slot, with no test of the
    /// active set: whichever set is the active one, each set's stored items are listed.
    #[test]
    fn gui_item_upgrade_on_show_0x00730280_lists_every_stored_item_by_set_then_slot() {
        let mut w = World::default();
        let a = follower(&mut w, "alistair", ACTIVE);
        let set1_main = stored(&mut w, a, 1, SLOT_MAIN);
        let set0_off = stored(&mut w, a, 0, SLOT_MAIN + 1);
        let set0_main = stored(&mut w, a, 0, SLOT_MAIN);
        let all = [(set0_main, a), (set0_off, a), (set1_main, a)];
        for active in [0, 1] {
            w.creature_data_mut(a).gear.active_weapon_set = active;
            assert_eq!(gui_item_upgrade_on_show(&w), all);
        }
    }

    /// The stored items only (`GetStoredItemIds` 0x00798190 walks the `EquipmentSet`s, not the live slots): what a
    /// creature has equipped is not listed.
    #[test]
    fn gui_item_upgrade_on_show_0x00730280_lists_no_equipped_item() {
        let mut w = World::default();
        let a = follower(&mut w, "alistair", ACTIVE);
        let held = w.add(
            ObjectType::Item,
            "sword",
            "sword",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        w.holdings_mut(a).unwrap().equipped.insert(SLOT_MAIN, held);
        let spare = stored(&mut w, a, 1, SLOT_MAIN);
        assert_eq!(gui_item_upgrade_on_show(&w), [(spare, a)]);
    }

    /// The loop at 0x00730380: an owner for each item at the same index, so the two lists are always as long.
    #[test]
    fn gui_item_upgrade_on_show_0x00730280_gives_each_item_its_owner() {
        let mut w = World::default();
        let hero = w.hero();
        let a = follower(&mut w, "alistair", ACTIVE);
        let h1 = stored(&mut w, hero, 1, SLOT_MAIN);
        let h2 = stored(&mut w, hero, 1, SLOT_MAIN + 1);
        let a1 = stored(&mut w, a, 1, SLOT_MAIN);
        assert_eq!(gui_item_upgrade_on_show(&w), [(h1, hero), (h2, hero), (a1, a)]);
    }

    /// 0x00730378: a creature that stores nothing adds no owner, so the next one's items keep their own.
    #[test]
    fn gui_item_upgrade_on_show_0x00730280_a_creature_storing_nothing_adds_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let a = follower(&mut w, "alistair", ACTIVE);
        let sword = stored(&mut w, a, 1, SLOT_MAIN);
        let lists = gui_item_upgrade_on_show(&w);
        assert_eq!(lists, [(sword, a)]);
        assert!(lists.iter().all(|(_, owner)| *owner != hero));
    }

    fn upgrade_tree_without_lists() -> Tree {
        let mut t = Tree::default();
        t.full_screens.show_only(Screen::ItemUpgrade);
        t
    }

    fn upgrade_tree(inactive: Vec<(ItemView, u32)>) -> Tree {
        let mut t = Tree {
            upgrade: Some(UpgradeView {
                backpack: Vec::new(),
                inactive,
            }),
            ..Default::default()
        };
        t.full_screens.show_only(Screen::ItemUpgrade);
        t
    }

    /// `GUIItemUpgrade`'s constructor (0x00730490) registers the scene as the token `GUIItemUpgrade` (0x00B1A2A0,
    /// SetObject at 0x007305CE): its paths are the screen's while it is up, and no one's while it is down.
    #[test]
    fn gui_item_upgrade_0x00730490_answers_its_token_while_up() {
        let item = ItemView {
            id: 7,
            ..Default::default()
        };
        let mut tree = upgrade_tree(vec![(item, 3)]);
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetItems.0"), Some("7".into()));
        tree.full_screens.pop_all();
        assert_eq!(get(&tree, "GUIItemUpgrade.InactiveWeaponSetItems.0"), None);
        assert_eq!(count(&tree, "GUIItemUpgrade.InactiveWeaponSetItems"), None);
    }

    /// `GUIItemUpgrade`'s constructor (0x00730490) adds `InactiveWeaponSetItems` (+0xC0, 0x00B1A288) and
    /// `InactiveWeaponSetOwners` (+0xDC, 0x00B1A270), each made from an empty vector (0x0073051F, 0x00730565): both
    /// start with no members, and both are always the same length.
    #[test]
    fn gui_item_upgrade_0x00730490_starts_both_lists_empty_and_alike() {
        let tree = upgrade_tree(Vec::new());
        assert_eq!(tree.count("GUIItemUpgrade.InactiveWeaponSetItems"), 0);
        assert_eq!(tree.count("GUIItemUpgrade.InactiveWeaponSetOwners"), 0);
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetItems.0"), None);
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetOwners.0.ID"), None);
        let filled = upgrade_tree(vec![(rune(1), 5), (rune(2), 6)]);
        assert_eq!(filled.count("GUIItemUpgrade.InactiveWeaponSetItems"), 2);
        assert_eq!(filled.count("GUIItemUpgrade.InactiveWeaponSetOwners"), 2);
    }

    /// The items list is an `ObjectIDArrayMemberLookup` (0x00635000): `InactiveWeaponSetItems.<n>` is an item, read
    /// field by field and rune slot by rune slot, and `InactiveWeaponSetOwners.<n>.ID` the owner's id at the same
    /// index.
    #[test]
    fn gui_item_upgrade_0x00730490_items_are_objects_and_owners_pair_by_index() {
        let axe = ItemView {
            id: 11,
            name: "Axe".into(),
            runes: vec![Some(rune(30)), None],
            ..Default::default()
        };
        let bow = ItemView {
            id: 12,
            name: "Bow".into(),
            ..Default::default()
        };
        let tree = upgrade_tree(vec![(axe, 4), (bow, 9)]);
        assert_eq!(
            tree.get("GUIItemUpgrade.InactiveWeaponSetItems.0.Name"),
            Some("Axe".into())
        );
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetItems.1"), Some("12".into()));
        assert_eq!(tree.count("GUIItemUpgrade.InactiveWeaponSetItems.0.RuneSlots"), 2);
        assert_eq!(
            tree.get("GUIItemUpgrade.InactiveWeaponSetItems.0.RuneSlots.0.Name"),
            Some("Rune 30".into())
        );
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetItems.0.RuneSlots.1"), None);
        assert_eq!(
            tree.get("GUIItemUpgrade.InactiveWeaponSetOwners.0.ID"),
            Some("4".into())
        );
        assert_eq!(
            tree.get("GUIItemUpgrade.InactiveWeaponSetOwners.1.ID"),
            Some("9".into())
        );
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetOwners.2.ID"), None);
    }

    /// `GUIItemUpgrade::Close` (0x00730440) runs `GUIScene::Close` first (the CALL 0x00A55910 at 0x00730444): the scene
    /// is no longer up. 0x0073045A: `FUN_005198d0(0)` on `InactiveWeaponSetItems` (+0xC0) resizes it to nothing: an
    /// item the show listed is no longer read, and the list counts none. 0x00730479: the same on
    /// `InactiveWeaponSetOwners` (+0xDC): no owner's id is read.
    #[test]
    fn gui_item_upgrade_close_0x00730440_takes_the_scene_down_and_empties_both_lists() {
        let mut tree = upgrade_tree(vec![(rune(1), 5), (rune(2), 6)]);
        assert!(tree.up(Screen::ItemUpgrade));
        assert_eq!(tree.count("GUIItemUpgrade.InactiveWeaponSetItems"), 2);
        assert_eq!(
            tree.get("GUIItemUpgrade.InactiveWeaponSetOwners.0.ID"),
            Some("5".into())
        );
        tree.full_screens.pop_all();
        assert!(!tree.up(Screen::ItemUpgrade));
        assert!(!tree.any_screen());
        assert_eq!(tree.count("GUIItemUpgrade.InactiveWeaponSetItems"), 0);
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetItems.0"), None);
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetItems.1.Name"), None);
        assert_eq!(tree.count("GUIItemUpgrade.InactiveWeaponSetItems.0.RuneSlots"), 0);
        assert_eq!(tree.count("GUIItemUpgrade.InactiveWeaponSetOwners"), 0);
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetOwners.0.ID"), None);
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetOwners.1.ID"), None);
    }

    /// `FUN_005198d0` with 0 resizes only a list with members (0x00519975 to 0x00519984): closing a screen whose lists
    /// are already empty, or that never had them made, leaves them empty.
    #[test]
    fn gui_item_upgrade_close_0x00730440_leaves_empty_lists_empty() {
        for mut tree in [upgrade_tree(Vec::new()), upgrade_tree_without_lists()] {
            tree.full_screens.pop_all();
            assert_eq!(tree.count("GUIItemUpgrade.InactiveWeaponSetItems"), 0);
            assert_eq!(tree.count("GUIItemUpgrade.InactiveWeaponSetOwners"), 0);
            assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetItems.0"), None);
        }
    }
}
