//! The inventory movie's full-pack flash; an item's view is paragon-data's (`paragon_data::item_views`).

use crate::ui::gui::SharedTree;
use paragon_core::gui::tree::Invoke;

/// A take that did not fit tells the inventory movie to flash its full overlay (`Inventory.FlashFullOverlay`, the
/// strings 0xB0F4C8 and 0xB0F4B4 sent by 0x004D20C0 from `CCCreature::HandleMessage` 0x006A1FD0 and 0x006A70E0; the
/// movie ignores the message argument). The container's own take (0x0074FCC0) sends none.
pub(super) fn flash_if_full(tree: &SharedTree, failed: bool) {
    if failed {
        tree.0
            .lock()
            .unwrap()
            .invokes
            .push(Invoke::new("inventory", "Inventory", "FlashFullOverlay"));
    }
}
