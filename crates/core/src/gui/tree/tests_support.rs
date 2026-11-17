//! Fixtures the tree's tests share.

use crate::gui::tree::Tree;
use crate::gui::views::Member;
use crate::gui::views::Slot;

pub(crate) fn tree() -> Tree {
    let mut m = Member {
        id: 4,
        name: "Hero".into(),
        tag: "player".into(),
        ..Member::default()
    };
    m.attributes.insert(7, (25.0, 90.0));
    Tree {
        members: vec![m],
        hero: 4,
        selection: vec![4],
        slots: vec![Slot {
            ability: 11106,
            icon: "ab_fire".into(),
            status: 1,
            ..Slot::default()
        }],
        ..Tree::default()
    }
}

/// A tree whose hero is Ana Cousland with the dog Rex, for ReplaceDesignerTags' tests (0x0051F110).
pub(crate) fn named_tree() -> Tree {
    let mut t = tree();
    t.names.first = "Ana".to_owned();
    t.names.last = "Cousland".to_owned();
    t.names.dog = "Rex".to_owned();
    t
}
