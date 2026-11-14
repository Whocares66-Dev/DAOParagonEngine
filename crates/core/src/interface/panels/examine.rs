//! The item examined (#19): the scene ItemExamine's show, which writes its three attributes into the data tree and pushes the
//! scene over the one up. The scene's reading is at the head of the app's ui/examine.rs.

use crate::interface::tree::{Screen, Tree};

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
    use crate::interface::gui::gui_item_examine;
    use crate::interface::scenes;

    /// 0x00720460 builds its scene from the name and file "ItemExamine" (0x00B17984, pushed at 0x0072048D and
    /// 0x0072049B): the screen of that name plays `itemexamine`, and that movie is the screen's.
    #[test]
    fn gui_item_examine_0x00720460_is_the_item_examine_movies_scene() {
        assert_eq!(scenes::named("ItemExamine"), Some(Screen::ItemExamine));
        assert_eq!(scenes::def(Screen::ItemExamine).movie, "itemexamine");
        assert_eq!(scenes::of_movie("itemexamine"), Screen::ItemExamine);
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
