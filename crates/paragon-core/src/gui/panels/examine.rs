//! The item examined (#19): the scene ItemExamine's show, which writes its three attributes into the data tree and
//! pushes the scene over the one up. The scene's reading is at the head of the app's ui/examine.rs.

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

    /// GUIItemExamine's constructor (0x00720460) registers these initial values on the movie's tree.
    #[test]
    fn item_examine_defaults() {
        let tree = Tree::default();
        for (field, value) in [("ItemToken", ""), ("RightSide", "0"), ("CheckRequirements", "0")] {
            assert_eq!(gui_item_examine(field).as_deref(), Some(value), "{field}");
            assert_eq!(
                tree.get(&format!("GUIItemExamine.{field}")).as_deref(),
                Some(value),
                "{field}"
            );
        }
    }

    /// Each ShowItemExamineMessage (0x00720010) replaces the token and both flags independently.
    #[test]
    fn show_replaces_the_token_and_flags() {
        let mut tree = Tree::default();
        tree.full_screens.show_only(Screen::Inventory);
        for (args, token, right, check) in [
            ("17 0 1", "17", "0", "1"),
            ("17 1 0", "17", "1", "0"),
            ("17 0 0", "17", "0", "0"),
            ("17 1 1", "17", "1", "1"),
            ("23 0 0", "23", "0", "0"),
        ] {
            show(&mut tree, args);
            assert_eq!(tree.get("GUIItemExamine.ItemToken").as_deref(), Some(token), "{args}");
            assert_eq!(tree.get("GUIItemExamine.RightSide").as_deref(), Some(right), "{args}");
            assert_eq!(
                tree.get("GUIItemExamine.CheckRequirements").as_deref(),
                Some(check),
                "{args}"
            );
            assert_eq!(tree.full_screens.base(), Screen::Inventory);
            assert_eq!(tree.top(), Screen::ItemExamine);
        }
    }

    /// `ShowAndPushScene(0x3A)` (0x0072006D) pushes the scene over the one up without popping it: the inventory stays
    /// the base, and ItemExamine is on top.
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

    /// `ShowAndPushScene` keeps the ring's last menu (+0x1D0) only for a scene in the ring (+0x1D4); ItemExamine is
    /// not, so the last menu stays the one shown before.
    #[test]
    fn handle_message_show_item_examine_message_0x00720010_leaves_the_rings_last_menu() {
        let mut tree = Tree::default();
        tree.full_screens.show_only(Screen::Journal);
        show(&mut tree, "17 0 0");
        assert_eq!(tree.full_screens.last_ring(), Screen::Journal);
    }

    /// 0x00720010 always calls ShowAndPushScene (0x00610CE0), which pushes even an already visible scene.
    #[test]
    fn a_second_show_pushes_the_scene_again() {
        let mut tree = Tree::default();
        tree.full_screens.show_only(Screen::Inventory);
        show(&mut tree, "17 1 1");
        show(&mut tree, "23 0 0");
        assert_eq!(
            tree.full_screens.ids(),
            [Screen::Inventory, Screen::ItemExamine, Screen::ItemExamine]
        );
    }

    /// A message name alone suffices (0x00524E30). Missing arguments leave the message defaults
    /// (0x0071FD60, 0x005270A0, 0x005270F0), which 0x00720010 still writes before pushing the scene.
    #[test]
    fn a_show_without_arguments_writes_message_defaults_and_pushes() {
        let mut tree = Tree::default();
        show(&mut tree, "17 1 1");
        tree.full_screens.pop();
        show(&mut tree, "");
        assert_eq!(tree.get("GUIItemExamine.ItemToken"), Some(String::new()));
        assert_eq!(tree.get("GUIItemExamine.RightSide"), Some("0".into()));
        assert_eq!(tree.get("GUIItemExamine.CheckRequirements"), Some("0".into()));
        assert_eq!(tree.top(), Screen::ItemExamine);
    }
}
