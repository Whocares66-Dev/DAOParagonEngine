use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::{SharedTree, item_views::flash_if_full};
use bevy::prelude::*;

pub(super) fn inventory_message(
    name: &str,
    args: &str,
    n: &[i32],
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let selected = || {
        let controlled = paragon_core::game::party::selection::controlled(world.party_state());
        tree.lock().selected_char.unwrap_or(controlled)
    };
    match name {
        // `RepairItemMessage` (CCItem's handler 0x00752CD0): the click (`PlayGUISound` row 0x4D, "Click") and the
        // item's slot 0x54 called with 0. A text reaches it through the text registry (`RegisterText` 0x006130A0), as a
        // movie's `SendMessage` does; no code of the exe sends it (the handler has no callers, DAOLib's dev notes), so
        // no shipped movie is known to (ledger_notes.csv).
        "RepairItem" | "RepairItemMessage" => {
            let Some(&item) = n.first() else { return true };
            let moved = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::game::items::repair_item_gui(f.game.world, item as u32)
            });
            tree.lock().gui_sounds.extend(moved.sound_row);
        }
        "SelectedChar.EquipItem" | "SelectedChar.UnequipItem" | "SelectedChar.DropItem" => {
            let Some(&item) = n.first() else { return true };
            let item = item as u32;
            let who = selected();
            let slot = n.get(1).copied().unwrap_or(255);
            // EquipItemMessage (0x006BE330) and UnequipItemMessage (0x006BC050): the click by the item's type, and
            // the inventory's full overlay for an unequip the backpack refused.
            let moved = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| match name {
                "SelectedChar.EquipItem" => paragon_core::game::items::equip_item_gui(&mut f.game, who, item, slot),
                "SelectedChar.UnequipItem" => paragon_core::game::items::unequip_item_gui(&mut f.game, who, item),
                _ => paragon_core::game::items::drop_item_gui(&mut f.game, who, item),
            });
            {
                let mut t = tree.lock();
                t.gui_sounds.extend(moved.sound_row);
            }
            flash_if_full(tree, moved.flash_full);
            info!("gui: {name} {item} {slot}: {}", moved.done);
        }
        // The quickbar's swap button (EffectBar.as `OnButtonAction`) and the swap key through it (keymap.rs
        // `SwapWeaponSets` → `Quickbar.SwitchWeaponSet` → the button's push): the creature's SwitchWeaponSetMessage, to
        // its handler (0x006AB380). The movie's `GUI.SelectedChar.SwitchWeaponSet` reaches that handler as
        // `SetQuickslot` does (DAOLib dev/GUI.md): `BuildSendMessage` (0x00524E30) cuts the text at its last dot, finds
        // the object `GUI.SelectedChar` in the data tree and sends the message to its receiver (slot +0x4C, the
        // creature the attribute holds).
        "SelectedChar.SwitchWeaponSet" => {
            let who = selected();
            crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gui::quickbar::handle_message_switch_weapon_set_message(&mut f.game, who);
            });
        }
        "SelectedChar.SwitchWeaponSetNow" => {
            if let Some(&set) = n.first() {
                let who = selected();
                crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                    paragon_core::game::items::switch_weapon_set(&mut f.game, who, set);
                });
            }
        }

        // The inventory's gift (its radial menu's Gift, or a gift dropped on the paperdoll): `GiftItem <follower>
        // <item>`, the follower the one selected in the party bar (gui_approval.rs).
        "GameModeController.GiftItem" => {
            let (Some(&follower), Some(&item)) = (n.first(), n.get(1)) else {
                return true;
            };
            info!("gui: gift {item} to {follower}");
            // The gift screen's GiftItemMessage handler (0x00718210, run by the message, no CALL of it); its DeliverNow
            // CALL is 0x007182A6.
            crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gui::gift::gift_item(&mut f.game, follower as u32, item as u32); // the handler's work, 0x007182A6
            });
        }

        "GUIItemExamine.ShowItemExamine" => paragon_core::gui::panels::examine::show(&mut tree.lock(), args),
        // `SetItemListFilterMessage` (GUIInventory's handler 0x00731B10): the backpack view's filter by the tab's key
        // (`FilteredGroupedItemView::SetFilterByKey`), and the screen keeps the tab (+0x1F4).
        "GUIInventory.SetItemListFilter" => tree.lock().category = n.first().copied().unwrap_or(0),
        // `SetBackpackSortMessage` (GUIInventory's handler 0x00731D60): `CCParty::SetBackpackSort` (0x00630380) sets
        // the backpack location's sort, the party's (saved as 16299), then the views are refreshed.
        "GUIInventory.SetBackpackSort" => {
            let sort = n.first().copied().unwrap_or(0);
            if world.party_state().backpack_sort != sort {
                world.party_state_mut().backpack_sort = sort;
            }
            tree.lock().sort = sort;
        }
        "GUIInventory.ClearNewlyAcquiredFlag" => {
            if let Some(&id) = n.first() {
                paragon_core::game::items::clear_newly_acquired(world, id as u32);
            }
        }

        _ => return false,
    }
    true
}
