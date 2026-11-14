//! The item examined (#19): the game's scene ItemExamine (0x3A), `itemexamine.gfx`, which the inventory's, the store's and
//! the item upgrade's radial menu opens with Inspect (`ItemUtils.ExamineItem`: `GUIItemExamine.ShowItemExamine <item token>
//! <right side> <check requirements>`).
//!
//! Read in the exe (GOG 1.05):
//! - The scene (its constructor 0x00720460) is layer 4, `b` 0 (no book), record flag 0x20 (modal: the movies under it get
//!   no mouse), and is the data tree's `GUIItemExamine` with three attributes: `ItemToken` (+0xC0, a string), `RightSide`
//!   (+0xE8) and `CheckRequirements` (+0xF8), and the message `ShowItemExamineMessage`.
//! - The message's handler (GUI::GUIItemExamine::HandleMessage_ShowItemExamineMessage, 0x00720010) writes the three from
//!   the message and shows the scene by 0x00610CE0 (0x3A), which shows a scene and pushes it on the GUI system's screen
//!   stack (+0x1E4) without popping what is there (DAOLib dev/GUI.md): over the inventory, which stays up under it, and no
//!   change of game mode.
//!
//! Read in the movie (`ItemExamine.as`): it reads the three, plays `left` or `right` by `RightSide`, and reads the item under
//! the token (`Name`, `BaseItemID`, `Icon`, `Cost`, `StackSize`, `Description`, `RuneSlots`, `Properties`, ...), which the
//! tree answers as the inventory's own lists; its Close and a right click send `GUI.HideGUIScreen ItemExamine`.

pub use paragon_core::panels::examine::show;

#[cfg(test)]
mod tests {
    use crate::ui::scenes;
    use crate::ui::tree::Screen;
    use paragon_gui::pointer::{
        FLAG_LOADING, FLAG_MODAL, SCENE_B_BOOK, SCENE_B_CLICK, SCENE_B_OUTRO, SCENE_B_WORLD_OFF, scene_b, scene_flags,
    };

    /// 0x00720460 passes `b` 0 (0x007204B6): no world off, no click, no book backing, no outro.
    #[test]
    fn gui_item_examine_0x00720460_b_is_zero() {
        assert_eq!(scene_b("itemexamine"), 0);
        let all = SCENE_B_WORLD_OFF | SCENE_B_CLICK | SCENE_B_BOOK | SCENE_B_OUTRO;
        assert_eq!(scene_b("itemexamine") & all, 0);
        assert!(!scenes::def(Screen::ItemExamine).book, "no book frame");
    }

    /// 0x00720460 passes flags 0x20 (0x007204B4): modal alone, not the loading flag.
    #[test]
    fn gui_item_examine_0x00720460_flags_are_modal() {
        assert_eq!(scene_flags("itemexamine"), FLAG_MODAL);
        assert_eq!(scene_flags("itemexamine") & FLAG_LOADING, 0);
    }
}
