//! The item upgrade screen's data (#222): what `GUIItemUpgrade` and the items' rune slots answer in the data tree while the scene
//! is up, and the screen's own copy changed as a rune goes in or out. The scene's reading is at the head of the app's
//! ui/upgrade.rs, which opens it and takes its messages into the world.

use crate::interface::tree::{ItemView, Screen, Tree};

/// What the screen reads beyond the members: the party's backpack in its own order (`Party.Backpack`), and the items of
/// the members' other weapon sets with their owners (`GUIItemUpgrade.InactiveWeaponSet*`).
#[derive(Clone, Debug, Default)]
pub struct UpgradeView {
    pub backpack: Vec<ItemView>,
    pub inactive: Vec<(ItemView, u32)>,
}

fn index(n: &str) -> Option<usize> {
    n.parse().ok()
}

/// The item a token names (`Party.Backpack.<n>`, `Party.Members.<i>.Equipment.<slot>`, `GUI.SelectedChar.Equipment.<slot>`,
/// `GUIItemUpgrade.InactiveWeaponSetItems.<n>`, each perhaps `.RuneSlots.<k>` below) and the rest of the path after it.
pub fn item_at<'a>(tree: &'a Tree, path: &[&str]) -> Option<(&'a ItemView, usize)> {
    let (mut item, mut used) = match path {
        ["Party", "Backpack", n, ..] => (tree.upgrade.as_ref()?.backpack.get(index(n)?)?, 3),
        ["GUIItemUpgrade", "InactiveWeaponSetItems", n, ..] => (&tree.upgrade.as_ref()?.inactive.get(index(n)?)?.0, 3),
        ["Party", "Members", i, "Equipment", n, ..] => {
            (tree.members.get(index(i)?)?.equipment.get(&n.parse::<i32>().ok()?)?, 5)
        }
        ["GUI", "SelectedChar", "Equipment", n, ..] => (
            tree.members
                .get(tree.selected)?
                .equipment
                .get(&n.parse::<i32>().ok()?)?,
            4,
        ),
        _ => return None,
    };
    while let ["RuneSlots", k, ..] = &path[used..] {
        item = item.runes.get(index(k)?)?.as_ref()?;
        used += 2;
    }
    Some((item, used))
}

fn item_at_mut<'a>(tree: &'a mut Tree, path: &[&str]) -> Option<&'a mut ItemView> {
    let selected = tree.selected;
    match path {
        ["Party", "Backpack", n] => tree.upgrade.as_mut()?.backpack.get_mut(index(n)?),
        ["GUIItemUpgrade", "InactiveWeaponSetItems", n] => {
            Some(&mut tree.upgrade.as_mut()?.inactive.get_mut(index(n)?)?.0)
        }
        ["Party", "Members", i, "Equipment", n] => tree
            .members
            .get_mut(index(i)?)?
            .equipment
            .get_mut(&n.parse::<i32>().ok()?),
        ["GUI", "SelectedChar", "Equipment", n] => tree
            .members
            .get_mut(selected)?
            .equipment
            .get_mut(&n.parse::<i32>().ok()?),
        _ => None,
    }
}

/// A path the screen answers while it is up: `Some(answer)`, `None` for one it does not know.
pub fn get(tree: &Tree, path: &str) -> Option<Option<String>> {
    if !tree.up(Screen::ItemUpgrade) {
        return None;
    }
    let parts: Vec<&str> = path.split('.').collect();
    let view = tree.upgrade.as_ref()?;
    match parts.as_slice() {
        // The list's notice (RuneList's observer): its string form.
        ["Party", "Backpack"] => {
            return Some(Some(
                view.backpack
                    .iter()
                    .map(|i| format!("{}x{}", i.id, i.stack))
                    .collect::<Vec<_>>()
                    .join(","),
            ));
        }
        ["GUIItemUpgrade", "InactiveWeaponSetOwners", n, "ID"] => {
            return Some(view.inactive.get(index(n)?).map(|(_, owner)| owner.to_string()));
        }
        _ => {}
    }
    let (item, used) = item_at(tree, &parts)?;
    let rest = &parts[used..];
    Some(if rest.is_empty() {
        Some(item.id.to_string())
    } else {
        item.field(rest)
    })
}

/// How many members a list of the screen has, none for a path it does not know.
pub fn count(tree: &Tree, path: &str) -> Option<usize> {
    let parts: Vec<&str> = path.split('.').collect();
    // An item's rune slots, on any screen (the inventory's and the record's tooltips count them too).
    if let [head @ .., "RuneSlots"] = parts.as_slice() {
        return Some(
            item_at(tree, head)
                .filter(|(_, used)| *used == head.len())
                .map_or(0, |(i, _)| i.runes.len()),
        );
    }
    if !tree.up(Screen::ItemUpgrade) {
        return None;
    }
    let view = tree.upgrade.as_ref()?;
    match parts.as_slice() {
        ["Party", "Backpack"] => Some(view.backpack.len()),
        ["GUIItemUpgrade", "InactiveWeaponSetItems" | "InactiveWeaponSetOwners"] => Some(view.inactive.len()),
        // The equipment's slots, by slot number (the movie asks each of 0 to the count): the highest one held, and one.
        // The movie asks each slot of 0 to the count: any length that covers every slot held lists the same items (the engine's own
        // array is `Equipment`'s slot vector, whose length this is not).
        ["Party", "Members", i, "Equipment"] => Some(
            tree.members
                .get(index(i)?)
                .and_then(|m| m.equipment.keys().max())
                .map_or(0, |s| usize::try_from(*s + 1).unwrap_or(0)),
        ),
        _ => None,
    }
}

/// The world's attach or detach done: the screen's copy of the item and the backpack changed with it (the rune moved between the
/// backpack and the slot), as the movie lists again at once and the copy is made from the world once a frame.
pub fn view_changed(tree: &mut Tree, message: &str) {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let n: Vec<i64> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    if !tree.up(Screen::ItemUpgrade) {
        return;
    }
    if let Some(token) = name.strip_suffix(".AttachRuneToItem") {
        let (Some(&rune), Some(&slot)) = (n.first(), n.get(1)) else {
            return;
        };
        let Some(view) = tree.upgrade.as_mut() else { return };
        let Some(at) = view.backpack.iter().position(|i| i64::from(i.id) == rune) else {
            return;
        };
        let parts: Vec<&str> = token.split('.').collect();
        let empty = item_at_mut(tree, &parts)
            .and_then(|i| i.runes.get(usize::try_from(slot).ok()?).map(Option::is_none))
            .unwrap_or(false);
        if !empty {
            return;
        }
        let rune = tree.upgrade.as_mut().map(|v| v.backpack.remove(at));
        if let Some(item) = item_at_mut(tree, &parts) {
            item.runes[slot as usize] = rune;
        }
    } else if let Some(token) = name.strip_suffix(".DetachRuneFromItem") {
        let Some(&slot) = n.first() else { return };
        let parts: Vec<&str> = token.split('.').collect();
        let Some(rune) = item_at_mut(tree, &parts).and_then(|i| i.runes.get_mut(usize::try_from(slot).ok()?)?.take())
        else {
            return;
        };
        if let Some(view) = tree.upgrade.as_mut() {
            view.backpack.push(rune);
        }
    }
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
    fn the_slots_are_read_and_a_rune_moves_at_once() {
        let sword = ItemView {
            id: 10,
            slots: 3,
            runes: vec![None, Some(rune(21))],
            ..Default::default()
        };
        let mut m = crate::interface::tree::Member {
            id: 4,
            ..Default::default()
        };
        m.equipment.insert(0, sword);
        let mut tree = Tree {
            members: vec![m],
            screen: Screen::ItemUpgrade,
            upgrade: Some(UpgradeView {
                backpack: vec![rune(20)],
                inactive: Vec::new(),
            }),
            ..Default::default()
        };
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
        view_changed(&mut tree, "Party.Members.0.Equipment.0.AttachRuneToItem 20 0");
        assert_eq!(tree.count("Party.Backpack"), 0);
        assert_eq!(tree.get("Party.Members.0.Equipment.0.RuneSlots.0"), Some("20".into()));
        view_changed(&mut tree, "Party.Members.0.Equipment.0.DetachRuneFromItem 1");
        assert_eq!(tree.count("Party.Backpack"), 1);
        // A filled slot takes no other.
        view_changed(&mut tree, "Party.Members.0.Equipment.0.AttachRuneToItem 21 0");
        assert_eq!(tree.get("Party.Members.0.Equipment.0.RuneSlots.0"), Some("20".into()));
        assert_eq!(tree.count("Party.Backpack"), 1);
    }

    fn upgrade_tree(inactive: Vec<(ItemView, u32)>) -> Tree {
        Tree {
            screen: Screen::ItemUpgrade,
            upgrade: Some(UpgradeView {
                backpack: Vec::new(),
                inactive,
            }),
            ..Default::default()
        }
    }

    /// `GUIItemUpgrade`'s constructor (0x00730490) registers the scene as the token `GUIItemUpgrade` (0x00B1A2A0, SetObject at
    /// 0x007305CE): its paths are the screen's while it is up, and no one's while it is down.
    #[test]
    fn gui_item_upgrade_0x00730490_answers_its_token_while_up() {
        let item = ItemView {
            id: 7,
            ..Default::default()
        };
        let mut tree = upgrade_tree(vec![(item, 3)]);
        assert_eq!(tree.get("GUIItemUpgrade.InactiveWeaponSetItems.0"), Some("7".into()));
        tree.screen = Screen::None;
        assert_eq!(get(&tree, "GUIItemUpgrade.InactiveWeaponSetItems.0"), None);
        assert_eq!(count(&tree, "GUIItemUpgrade.InactiveWeaponSetItems"), None);
    }

    /// `GUIItemUpgrade`'s constructor (0x00730490) adds `InactiveWeaponSetItems` (+0xC0, 0x00B1A288) and
    /// `InactiveWeaponSetOwners` (+0xDC, 0x00B1A270), each made from an empty vector (0x0073051F, 0x00730565): both start
    /// with no members, and both are always the same length.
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

    /// The items list is an `ObjectIDArrayMemberLookup` (0x00635000): `InactiveWeaponSetItems.<n>` is an item, read field by
    /// field and rune slot by rune slot, and `InactiveWeaponSetOwners.<n>.ID` the owner's id at the same index.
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
}
