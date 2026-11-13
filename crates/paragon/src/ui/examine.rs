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

/// GUI::GUIItemExamine::GUIItemExamine 0x00720460: an attribute of the scene's `GUIItemExamine` node that the message has
/// not written yet, as the constructor makes it: `ItemToken` (+0xC0) from the empty string (0x00720515-0x0072052F),
/// `RightSide` (+0xE8) and `CheckRequirements` (+0xF8) from a zeroed byte (0x0072054D, 0x00720562), filed under those names
/// in the node (0x00720612, 0x00720673, 0x007206D2). Any other name is not the node's.
pub fn gui_item_examine(name: &str) -> Option<String> {
    match name {
        "ItemToken" => Some(String::new()),
        "RightSide" | "CheckRequirements" => Some("0".into()),
        _ => None,
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::scenes;
    use paragon_gui::pointer::{
        FLAG_LOADING, FLAG_MODAL, SCENE_B_BOOK, SCENE_B_CLICK, SCENE_B_OUTRO, SCENE_B_WORLD_OFF, scene_b, scene_flags,
    };

    /// 0x00720460 builds its scene from the name and file "ItemExamine" (0x00B17984, pushed at 0x0072048D and
    /// 0x0072049B): the screen of that name plays `itemexamine`, and that movie is the screen's.
    #[test]
    fn gui_item_examine_0x00720460_is_the_item_examine_movies_scene() {
        assert_eq!(scenes::named("ItemExamine"), Some(Screen::ItemExamine));
        assert_eq!(scenes::def(Screen::ItemExamine).movie, "itemexamine");
        assert_eq!(scenes::of_movie("itemexamine"), Screen::ItemExamine);
    }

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

    /// `ItemToken` (+0xC0) is made from the empty string (0x00720515-0x0072052F) and filed by name (0x00720612).
    #[test]
    fn gui_item_examine_0x00720460_item_token_starts_empty() {
        assert_eq!(gui_item_examine("ItemToken"), Some(String::new()));
        let tree = Tree::default();
        assert_eq!(tree.get("GUIItemExamine.ItemToken"), Some(String::new()));
    }

    /// `RightSide` (+0xE8) is made from a zeroed byte (0x0072054D) and filed by name (0x00720673).
    #[test]
    fn gui_item_examine_0x00720460_right_side_starts_false() {
        assert_eq!(gui_item_examine("RightSide"), Some("0".into()));
        let tree = Tree::default();
        assert_eq!(tree.get("GUIItemExamine.RightSide"), Some("0".into()));
    }

    /// `CheckRequirements` (+0xF8) is made from a zeroed byte (0x00720562) and filed by name (0x007206D2).
    #[test]
    fn gui_item_examine_0x00720460_check_requirements_starts_false() {
        assert_eq!(gui_item_examine("CheckRequirements"), Some("0".into()));
        let tree = Tree::default();
        assert_eq!(tree.get("GUIItemExamine.CheckRequirements"), Some("0".into()));
    }

    /// The node files three names alone (0x00720612, 0x00720673, 0x007206D2): no other name is answered by them.
    #[test]
    fn gui_item_examine_0x00720460_files_three_names_only() {
        for name in ["Name", "itemtoken", "Rightside", "ShowItemExamineMessage", ""] {
            assert_eq!(gui_item_examine(name), None, "{name}");
        }
    }

    /// The constructor gives only the starting values: the show (0x00720010) writes the three, and they read back as
    /// written.
    #[test]
    fn gui_item_examine_0x00720460_written_attributes_read_as_written() {
        let mut tree = Tree::default();
        show(&mut tree, "17 1 1");
        assert_eq!(tree.get("GUIItemExamine.ItemToken"), Some("17".into()));
        assert_eq!(tree.get("GUIItemExamine.RightSide"), Some("1".into()));
        assert_eq!(tree.get("GUIItemExamine.CheckRequirements"), Some("1".into()));
        assert!(tree.up(Screen::ItemExamine));
    }

    /// A show with no token writes nothing: the constructor's values stay.
    #[test]
    fn gui_item_examine_0x00720460_values_stay_through_a_show_without_a_token() {
        let mut tree = Tree::default();
        show(&mut tree, "");
        assert_eq!(tree.get("GUIItemExamine.ItemToken"), Some(String::new()));
        assert_eq!(tree.get("GUIItemExamine.RightSide"), Some("0".into()));
        assert_eq!(tree.get("GUIItemExamine.CheckRequirements"), Some("0".into()));
    }
}
