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

use crate::ui::tree::{Screen, Tree};

/// script.ldf's id of the scene (0x3A), as `EVENT_TYPE_GUI_OPENED` is given it.
pub const SCENE: i32 = 58;

/// `GUIItemExamine.ShowItemExamine <token> <right side> <check requirements>`: the three attributes written, the scene
/// pushed over the one up (0x00720010).
pub fn show(tree: &mut Tree, args: &str) {
    let mut parts = args.split_whitespace();
    let (Some(token), right, check) = (parts.next(), parts.next(), parts.next()) else {
        return;
    };
    let flag = |v: Option<&str>| if v.is_some_and(|v| v != "0") { "1" } else { "0" };
    tree.written.insert("GUIItemExamine.ItemToken".into(), token.to_owned());
    tree.written
        .insert("GUIItemExamine.RightSide".into(), flag(right).into());
    tree.written
        .insert("GUIItemExamine.CheckRequirements".into(), flag(check).into());
    if !tree.up(Screen::ItemExamine) {
        tree.pushed.push(Screen::ItemExamine);
    }
}
