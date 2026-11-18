//! The item examined (#19): the scene ItemExamine's show, which writes its three attributes into the data tree and pushes the
//! scene over the one up. The scene's reading is at the head of the app's ui/examine.rs.

use crate::gui::tree::Tree;

use crate::gui::full_screen::Screen;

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
        tree.full_screens.show_and_push(Screen::ItemExamine);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::system::gui_item_examine;

    /// 0x00720460 builds its scene from the name and file "ItemExamine" (0x00B17984, pushed at 0x0072048D and
    /// 0x0072049B): the screen of that name plays `itemexamine`, and that movie is the screen's.
    #[test]
    fn gui_item_examine_0x00720460_is_the_item_examine_movies_scene() {
        assert_eq!(Screen::named("ItemExamine"), Some(Screen::ItemExamine));
        assert_eq!(Screen::ItemExamine.movie(), "itemexamine");
        assert_eq!(Screen::of_movie("itemexamine"), Screen::ItemExamine);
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

    /// The message's token (+4) is written to `ItemToken` (+0xC0, slot 0x54 at 0x0072002B) and reads back as written.
    #[test]
    fn handle_message_show_item_examine_message_0x00720010_writes_the_item_token() {
        let mut tree = Tree::default();
        show(&mut tree, "17 0 0");
        assert_eq!(tree.get("GUIItemExamine.ItemToken"), Some("17".into()));
    }

    /// The message's byte +0x20 is written to `RightSide` (+0xE8, 0x00720041): set is 1, clear is 0.
    #[test]
    fn handle_message_show_item_examine_message_0x00720010_writes_right_side() {
        let mut tree = Tree::default();
        show(&mut tree, "17 1 0");
        assert_eq!(tree.get("GUIItemExamine.RightSide"), Some("1".into()));
        show(&mut tree, "17 0 0");
        assert_eq!(tree.get("GUIItemExamine.RightSide"), Some("0".into()));
    }

    /// The message's byte +0x21 is written to `CheckRequirements` (+0xF8, 0x00720057), apart from `RightSide`.
    #[test]
    fn handle_message_show_item_examine_message_0x00720010_writes_check_requirements() {
        let mut tree = Tree::default();
        show(&mut tree, "17 0 1");
        assert_eq!(tree.get("GUIItemExamine.CheckRequirements"), Some("1".into()));
        assert_eq!(tree.get("GUIItemExamine.RightSide"), Some("0".into()));
        show(&mut tree, "17 1 0");
        assert_eq!(tree.get("GUIItemExamine.CheckRequirements"), Some("0".into()));
        assert_eq!(tree.get("GUIItemExamine.RightSide"), Some("1".into()));
    }

    /// `ShowAndPushScene(0x3A)` (0x0072006D) pushes the scene over the one up without popping it: the inventory stays the
    /// base, and ItemExamine is on top.
    #[test]
    fn handle_message_show_item_examine_message_0x00720010_pushes_over_the_screen_up() {
        let mut tree = Tree::default();
        tree.full_screens.show_only(Screen::Inventory);
        show(&mut tree, "17 1 1");
        assert_eq!(tree.full_screens.base(), Screen::Inventory);
        assert!(tree.up(Screen::Inventory));
        assert_eq!(tree.top(), Screen::ItemExamine);
        assert_eq!(tree.full_screens.ids(), [Screen::Inventory, Screen::ItemExamine]);
    }

    /// `ShowAndPushScene` keeps the ring's last menu (+0x1D0) only for a scene in the ring (+0x1D4); ItemExamine is not,
    /// so the last menu stays the one shown before.
    #[test]
    fn handle_message_show_item_examine_message_0x00720010_leaves_the_rings_last_menu() {
        assert!(!crate::gui::full_screen::CYCLE.contains(&Screen::ItemExamine));
        let mut tree = Tree::default();
        tree.full_screens.show_only(Screen::Journal);
        show(&mut tree, "17 0 0");
        assert_eq!(tree.full_screens.last_ring(), Screen::Journal);
    }

    /// A second show while the scene is up writes the new values; the scene stays over the same screen.
    #[test]
    fn handle_message_show_item_examine_message_0x00720010_a_second_show_rewrites_the_values() {
        let mut tree = Tree::default();
        tree.full_screens.show_only(Screen::Inventory);
        show(&mut tree, "17 1 1");
        show(&mut tree, "23 0 0");
        assert_eq!(tree.get("GUIItemExamine.ItemToken"), Some("23".into()));
        assert_eq!(tree.get("GUIItemExamine.RightSide"), Some("0".into()));
        assert_eq!(tree.get("GUIItemExamine.CheckRequirements"), Some("0".into()));
        assert_eq!(tree.full_screens.base(), Screen::Inventory);
        assert_eq!(tree.top(), Screen::ItemExamine);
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
