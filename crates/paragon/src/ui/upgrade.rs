//! The item upgrade screen (#222): the game's itemupgrade.gfx (the full-screen GUI `ItemUpgrade`, scene 0x25, layer 3, no
//! book), where the party's runes go into its weapons' and armour's rune slots. OpenItemUpgradeGUI opens it (Sandal's and
//! Bodahn's conversations); the runes themselves are paragon-core's runes.rs.
//!
//! What was taken from where:
//! - The command: OpenItemUpgradeGUI (0x0065AC40) is `SetFullScreenGUIMessage("ItemUpgrade")` (0x0060B260: the scene by
//!   name, GUI mode 3, which pauses), no arguments and no conditions (DAOLib dev/script_commands/stores.md); the script crate
//!   keeps the request (`item_upgrade_asked`).
//! - The scene: `GUIItemUpgrade` (ctor 0x00730490) registers `GUIItemUpgrade.InactiveWeaponSetItems` and
//!   `.InactiveWeaponSetOwners`, two object id arrays. `OnShow` (0x00730280) fills them: for each creature of the party pool
//!   (CCParty +0x244, in its order) the creature's `Equipment::GetStoredItemIds` (0x00798190: the item in every slot of every
//!   `EquipmentSet`) appended to the items, and the creature's id appended to the owners until they are as long. Here core's
//!   `weapon_sets` are the stored items: `Equipment::SwitchToSet` (0x007977D0) takes the incoming set's items out of its
//!   `EquipmentSet` as it equips them and files the outgoing set's items in theirs, so the active set's own is empty and the walk
//!   lists the sets not active, which is what `weapon_sets` holds (core's items/equipment.rs `switch_sets`).
//! - The movie (itemupgrade.gfx's ActionScript, FFDec export of the install's movie): `UpgradeableItemList` lists, for
//!   each of `Party.Members` (or `Party.PoolMembers` where `Party.InCamp` is not 0) every `Equipment.<n>` with rune slots,
//!   then its inactive set's items, then every `Party.Backpack.<n>` with rune slots or `Damaged`; `RuneList` lists the
//!   backpack's items whose `RuneSlotMask` meets the item's `EquippableSlots`, and observes `Party.Backpack`; a slot is
//!   `<item>.RuneSlots.<k>`, empty where it reads null. A rune put in sends `<item>.AttachRuneToItem <rune> <slot>`, one
//!   taken out (dragged back, or the radial menu's Remove) `<item>.DetachRuneFromItem <slot>`, and the movie lists again
//!   at once; Close sends `GUI.HideFullScreenGUI`.
//! - The item's fields: `RuneSlots` is the item's +0x4BC and `RuneSlotMask` its +0x4D8, bitm_base's `RuneSlots` (hash
//!   0x7AF8B426, read at 0x007547D6 in 0x007546F0, which registers both names at 0x00754F80 and 0x00754FE7).
//! - Showing the scene raises EVENT_TYPE_GUI_OPENED with its id, 37 (gui.rs's scene_events).
//!
//! The messages run inside the movie's send in the game, and so here (gui.rs `dispatch`): the world's change is made, and the
//! screen's copy is changed with it ([`view_changed`]) for the movie's lists right after, and rebuilt from the world once a
//! frame.

use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::{ItemView, Screen, Tree};
use bevy::prelude::*;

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
fn item_at<'a>(tree: &'a Tree, path: &[&str]) -> Option<(&'a ItemView, usize)> {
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

/// OpenItemUpgradeGUI's screen, opened once nothing else is up and no conversation or cutscene runs (Sandal's line asks
/// for it inside his conversation; it opens once the conversation is over, as the store's does: the request for the GUI mode waits,
/// `GameModeController::TakeRequest` 0x00640C60).
pub(crate) fn open(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>) {
    let mut t = tree.0.lock().unwrap();
    if t.front_end != 2 || !world.0.interface.item_upgrade_asked {
        return;
    }
    if t.screen == Screen::ItemUpgrade {
        world.0.interface.item_upgrade_asked = false;
        return;
    }
    if t.game_mode.is_dialog_or_cutscene() || t.popup {
        return;
    }
    world.0.interface.item_upgrade_asked = false;
    // SetFullScreenGUIMessage closes the full-screen GUI up before (GUI.md, "Short answers" 4).
    t.show_screen(Screen::ItemUpgrade);
    world.0.interface.open_container = None;
    info!("gui: item upgrade opened");
}

/// The screen's messages: a rune put in or taken out. True where it was one.
pub(crate) fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let n: Vec<i64> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    let (token, attach) = if let Some(t) = name.strip_suffix(".AttachRuneToItem") {
        (t, true)
    } else if let Some(t) = name.strip_suffix(".DetachRuneFromItem") {
        (t, false)
    } else {
        return false;
    };
    // The item the token names, from the copy the movie read it in (its id there is the world's).
    let item = {
        let t = tree.0.lock().unwrap();
        let parts: Vec<&str> = token.split('.').collect();
        item_at(&t, &parts)
            .filter(|(_, used)| *used == parts.len())
            .map(|(i, _)| i.id)
    };
    let Some(item) = item else {
        info!("gui: {name}: no item at {token}");
        return true;
    };
    let done = crate::scripting::with_functions(world, install, cache, Some(talks), |f| match (attach, n.as_slice()) {
        (true, [rune, slot, ..]) => {
            paragon_core::runes::attach_rune(f, item, *rune as u32, usize::try_from(*slot).unwrap_or(usize::MAX))
        }
        (false, [slot, ..]) => paragon_core::runes::detach_rune(f, item, usize::try_from(*slot).unwrap_or(usize::MAX)),
        _ => false,
    });
    info!(
        "gui: {name} {args} on {item}: {}",
        if done { "done" } else { "refused" }
    );
    if done {
        view_changed(&mut tree.0.lock().unwrap(), message);
    }
    true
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
        let mut m = crate::ui::tree::Member {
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
