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

/// SetCombatTrees (0x006A7F30) and UpdateWeaponTrees (0x006A56B0) reorder the same list.
/// Resolve each distinct order once per action. A missing or unreadable variant must not
/// inherit the node selected by another order.
pub(crate) fn action_clips<T: Copy>(
    install: &paragon_assets::Index,
    arrangements: &[TreeSet],
    pause: Option<&str>,
    mut make: impl FnMut(&str) -> Option<T>,
) -> Vec<(i32, u64, T)> {
    use crate::scripting::performer::clips::tree_file;
    use paragon_core::game::performing::{CASTS, DEATHS, OVERLAYS, TWITCHES, own_clip};

    let mut orders = Vec::with_capacity(arrangements.len());
    for set in arrangements {
        if !orders.iter().any(|&(stamp, _)| stamp == set.stamp()) {
            orders.push((set.stamp(), set));
        }
    }
    let swings = crate::scripting::attack::swings(install);
    let actions = swings
        .iter()
        .copied()
        .chain(CASTS)
        .chain(DEATHS)
        .chain(TWITCHES)
        .chain(OVERLAYS);
    let mut clips = Vec::new();
    let mut variants = Vec::<(String, Option<T>)>::with_capacity(orders.len());
    for row in actions {
        variants.clear();
        for &(stamp, set) in &orders {
            let Some(file) = own_clip(row, tree_file(install, set, row), pause) else {
                continue;
            };
            let made = if let Some((_, clip)) = variants.iter().find(|(name, _)| name == &file) {
                *clip
            } else {
                let clip = make(&file);
                variants.push((file, clip));
                clip
            };
            if let Some(clip) = made {
                clips.push((row, stamp, clip));
            }
        }
    }
    clips
}

#[test]
fn action_rows_share_a_matching_file_but_never_a_missing_variant() {
    use crate::scripting::install_data::test_table;
    use paragon_formats::gda::Cell::{Int, Text};
    let install = crate::scripting::performer::tests_support::pose_install();
    install.add_virtual_file(
        "test",
        "anim_base.gda",
        test_table(&["ID", "AnimName"], &[&[Int(250), Text("die".into())]]),
    );
    install.add_virtual_file("test", "drawn.anb", test_tree("die", "drawn.die.ani"));
    let mut base = TreeSet::default();
    base.add("pose");
    let mut sheathed = base.clone();
    sheathed.add("drawn");
    let mut drawn = TreeSet::default();
    drawn.add("drawn");
    drawn.add("pose");
    let orders = [
        base.clone(),
        drawn.clone(),
        base.clone(),
        sheathed.clone(),
        TreeSet::default(),
    ];
    let mut made = Vec::new();
    let clips = action_clips(&install, &orders, None, |file| {
        made.push(file.to_owned());
        Some(made.len())
    });
    assert_eq!(made, ["die.ani", "drawn.die.ani"]);
    assert_eq!(
        clips,
        [
            (250, base.stamp(), 1),
            (250, drawn.stamp(), 2),
            (250, sheathed.stamp(), 1)
        ]
    );
    // The drawn tree contains the winning node but its ANI cannot be loaded.
    let clips = action_clips(&install, &orders, None, |file| install.has(file).then_some(1));
    assert_eq!(clips, [(250, base.stamp(), 1), (250, sheathed.stamp(), 1)]);
}

#[cfg(test)]
fn test_tree(name: &str, file: &str) -> Vec<u8> {
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};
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
    tree.string(at, 4024, name);
    tree.string(at, 4025, file);
    tree.u32(at, 4027, 1);
    tree.save()
}

#[test]
fn walk_uses_the_appearances_movement_leaf_only() {
    let install = paragon_assets::Index::build(&std::env::temp_dir().join("paragon-walk-tree"), None, None).unwrap();
    install.add_virtual_file("test", "spider.anb", test_tree("WalkF", "spider.walk.ani"));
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
