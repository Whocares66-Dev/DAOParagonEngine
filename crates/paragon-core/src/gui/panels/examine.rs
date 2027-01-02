//! The item examined (#19): the scene ItemExamine's show, which writes its three attributes into the data tree and
//! pushes the scene over the one up. The scene's reading is at the head of the app's ui/examine.rs.

use crate::gui::tree::Tree;

use crate::gui::full_screen::Screen;

/// Typed storage for `GUIItemExamine`'s three attributes (`GUI::GUIItemExamine::GUIItemExamine` 0x00720460).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemExamineState {
    pub item_token: String,
    pub right_side: bool,
    pub check_requirements: bool,
}

impl ItemExamineState {
    pub fn get(&self, field: &str) -> Option<String> {
        match field {
            "ItemToken" => Some(self.item_token.clone()),
            "RightSide" => Some(u8::from(self.right_side).to_string()),
            "CheckRequirements" => Some(u8::from(self.check_requirements).to_string()),
            _ => None,
        }
    }

    pub fn set(&mut self, field: &str, value: &str) -> bool {
        let parse_bool = |v: &str| {
            let s = v.trim();
            s.eq_ignore_ascii_case("true") || s.parse::<f64>().is_ok_and(|n| n != 0.0)
        };
        match field {
            "ItemToken" => value.clone_into(&mut self.item_token),
            "RightSide" => self.right_side = parse_bool(value),
            "CheckRequirements" => self.check_requirements = parse_bool(value),
            _ => return false,
        }
        true
    }
}

/// `GUIItemExamine.ShowItemExamine <token> <right side> <check requirements>` (0x00720010): reads `ItemToken` via
/// `InputStringDataStream::ReadString` (0x004EAB70) and the two booleans via `ReadBool` (0x004EAC00; `"0"` -> false,
/// `"1"` -> true, non-numeric tokens such as `"false"` fail and leave default false), writes the three attributes, and
/// pushes the scene over the one up (`ShowAndPushScene` 0x00610CE0), again if it is up.
pub fn show(tree: &mut Tree, args: &str) {
    let mut stream = crate::gui::panels::messages::InputStringStream::new(args);
    let token = stream.read_string().unwrap_or_default().to_owned();
    let right_side = stream.read_bool().unwrap_or(false);
    let check_requirements = stream.read_bool().unwrap_or(false);
    tree.item_examine.item_token = token;
    tree.item_examine.right_side = right_side;
    tree.item_examine.check_requirements = check_requirements;
    tree.full_screens.show_and_push(Screen::ItemExamine);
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

    /// `ShowItemExamineMessage::Read` (0x0071FF60) reads `ItemToken` with `ReadString` (0x004EAB70) and both flags
    /// with `ReadBool` (0x004EAC00, `wstringstream >> bool`): non-numeric text like `"false"` or `"2"` fails extraction
    /// (leaving false and poisoning later reads on the same stream), while `"1x"` parses `true` and stops at `'x'`.
    #[test]
    fn show_reads_bools_and_quoted_tokens_with_input_string_data_stream() {
        let mut tree = Tree::default();
        for (args, token, right, check) in [
            ("17 false 1", "17", "0", "0"),
            ("17 0 false", "17", "0", "0"),
            ("17 2 1", "17", "0", "0"),
            ("17 1x 1", "17", "1", "0"),
            ("\"my item\" 1 0", "my item", "1", "0"),
            ("\"\" 0 1", "", "0", "1"),
        ] {
            show(&mut tree, args);
            assert_eq!(tree.get("GUIItemExamine.ItemToken").as_deref(), Some(token), "{args}");
            assert_eq!(tree.get("GUIItemExamine.RightSide").as_deref(), Some(right), "{args}");
            assert_eq!(
                tree.get("GUIItemExamine.CheckRequirements").as_deref(),
                Some(check),
                "{args}"
            );
        }
    }
}
