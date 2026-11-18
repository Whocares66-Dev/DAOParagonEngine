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
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;

use paragon_core::gui::panels::upgrade::item_at;
use paragon_core::gui::panels::upgrade::view_changed;

/// OpenItemUpgradeGUI's screen, opened once nothing else is up and no conversation or cutscene runs (Sandal's line asks
/// for it inside his conversation; it opens once the conversation is over, as the store's does: the request for the GUI mode waits,
/// `GameModeController::TakeRequest` 0x00640C60).
pub(crate) fn open(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>) {
    let mut t = tree.0.lock().unwrap();
    if t.front_end != 2 || !world.0.interface.item_upgrade_asked {
        return;
    }
    if t.up(Screen::ItemUpgrade) {
        world.0.interface.item_upgrade_asked = false;
        return;
    }
    if t.game_mode.is_dialog_or_cutscene() || t.popup {
        return;
    }
    world.0.interface.item_upgrade_asked = false;
    // SetFullScreenGUIMessage closes the full-screen GUI up before (GUI.md, "Short answers" 4).
    t.full_screens.show_only(Screen::ItemUpgrade);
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
    talks: &crate::conversation::dialogue::talks::Talks,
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
        (true, [rune, slot, ..]) => paragon_core::game::items::runes::attach_rune(
            f,
            item,
            *rune as u32,
            usize::try_from(*slot).unwrap_or(usize::MAX),
        ),
        (false, [slot, ..]) => {
            paragon_core::game::items::runes::detach_rune(f, item, usize::try_from(*slot).unwrap_or(usize::MAX))
        }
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
