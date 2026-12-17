//! A creature's animation set's trees as the app builds them: the list core keeps (`paragon_core::animation::trees`,
//! from the readings of `BuildModel` 0x006BDC70, `LoadAppearanceTree` 0x006A1470, `SetCombatTrees` 0x006A7F30,
//! `UpdateWeaponTrees` 0x006A56B0 and `ApplyWieldModelTrees` 0x006B78D0), made over the install's tables and files. The
//! list is the one place the order of a creature's trees is kept: each clip a row names is the first tree's of it that
//! has the row.

use crate::scripting::install_data::InstallData;
use paragon_core::animation::trees::{AppearanceTrees, TreeSet};

/// Whether the install has a resource of this name (the test `LoadAppearanceTree` makes of a `_fem` tree, 0x006A1470).
pub(crate) fn has_resource(install: &paragon_assets::Index) -> impl Fn(&str) -> bool + '_ {
    |name| install.has(name)
}

/// The trees an appearance's model loads (`TreeSet::for_appearance`), no weapon's among them: what a creature seen only
/// by its row of apr_base has, with the gender 2 for a woman.
pub(crate) fn appearance_set(install: &paragon_assets::Index, appearance: i32, gender: i32) -> TreeSet {
    let data = InstallData::new(install, None);
    TreeSet::for_appearance(
        &AppearanceTrees::of(&data, appearance),
        gender == 2,
        &has_resource(install),
    )
}

/// The walkf leaf weighted by the movement controller (0x00A6B82F), in the tree selected by LoadAppearance.
pub(crate) fn walk_file(install: &paragon_assets::Index, movement_tree: &str) -> Option<String> {
    if movement_tree.is_empty() {
        return None;
    }
    install.tree_node_clip(&format!("{movement_tree}.anb"), "walkf")
}

#[test]
fn walk_uses_the_appearances_movement_leaf_only() {
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};
    let install = paragon_assets::Index::build(&std::env::temp_dir().join("paragon-walk-tree"), None, None).unwrap();
    let mut tree = Writer::new("ANBT", "V1.0");
    let node = tree.add_template(
        "NODE",
        &[
            FieldSpec::scalar(4024, Type::String),
            FieldSpec::scalar(4025, Type::String),
            FieldSpec::scalar(4027, Type::U32),
        ],
    );
    let root = tree.root("TREE", &[FieldSpec::of_struct(4021, node, LIST)]);
    let at = tree.structs(root, 4021, 1)[0];
    tree.string(at, 4024, "WalkF");
    tree.string(at, 4025, "spider.walk.ani");
    tree.u32(at, 4027, 1);
    install.add_virtual_file("test", "spider.anb", tree.save());
    install.add_virtual_file("test", "mov.walkf.ani", vec![]);
    assert_eq!(walk_file(&install, "spider").as_deref(), Some("spider.walk.ani"));
    assert_eq!(walk_file(&install, "missing"), None);
    assert_eq!(walk_file(&install, ""), None);
}

#[test]
fn humanoid_movement_trees_supply_readable_walk_cycles() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    for gender in [1, 2] {
        let moves = paragon_core::ai::movement::load_appearance(
            &InstallData::new(&install, None),
            1,
            gender,
            &has_resource(&install),
        );
        let file = walk_file(&install, &moves.movement_tree).unwrap();
        paragon_data::animation_clips::read_clip(&install, &file).unwrap();
    }
}
