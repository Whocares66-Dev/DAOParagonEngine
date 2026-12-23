//! The inventory movie's full-pack flash; an item's view is paragon-data's (`paragon_data::item_views`).

use crate::ui::gui::SharedTree;
use paragon_core::gui::tree::Invoke;

/// A take that did not fit tells the inventory movie to flash its full overlay (`Inventory.FlashFullOverlay`, the
/// strings 0xB0F4C8 and 0xB0F4B4 sent by 0x004D20C0 as `InvokeCallbackMessage` from `CCCreature::HandleMessage`
/// 0x006A1FD0 and 0x006A70E0; the movie ignores the empty string argument). Passing `Some(String::new())` marks it as
/// an `InvokeCallbackMessage` (matching `store::flash_full_overlay`), so `deliver_callbacks` drops it when `inventory`
/// is not loaded instead of leaving it queued for the next time Inventory opens. The container's own take (0x0074FCC0)
/// sends none.
pub(super) fn flash_if_full(tree: &SharedTree, failed: bool) {
    if failed {
        let mut t = tree.lock();
        let object = if t.controller.console_ui_active() && t.container.is_some() {
            "Container"
        } else {
            "Inventory"
        };
        let mut invoke = Invoke::new("inventory", object, "FlashFullOverlay");
        invoke.argument = Some(String::new());
        t.invokes.push(invoke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flash_if_full_marks_callback_argument_so_closed_movie_drops_it() {
        let tree = SharedTree::default();
        flash_if_full(&tree, false);
        assert!(tree.lock().invokes.is_empty());

        flash_if_full(&tree, true);
        let invokes = tree.lock().invokes.clone();
        assert_eq!(invokes.len(), 1);
        assert_eq!(invokes[0].movie, "inventory");
        assert_eq!(invokes[0].object, "Inventory");
        assert_eq!(invokes[0].method, "FlashFullOverlay");
        assert_eq!(invokes[0].argument.as_deref(), Some(""));
    }

    #[test]
    fn flash_if_full_targets_container_class_in_console_container_mode() {
        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.controller.active = true;
            t.controller.console_movies_available = true;
            t.container = Some(Default::default());
        }
        flash_if_full(&tree, true);
        let invokes = tree.lock().invokes.clone();
        assert_eq!(invokes.len(), 1);
        assert_eq!(invokes[0].movie, "inventory");
        assert_eq!(invokes[0].object, "Container");
        assert_eq!(invokes[0].method, "FlashFullOverlay");
        assert_eq!(invokes[0].argument.as_deref(), Some(""));
    }
}
