//! A creature's animation set's trees as the app builds them: the list core keeps (`paragon_core::animation::trees`,
//! from the readings of `BuildModel` 0x006BDC70, `LoadAppearanceTree` 0x006A1470, `SetCombatTrees` 0x006A7F30,
//! `UpdateWeaponTrees` 0x006A56B0 and `ApplyWieldModelTrees` 0x006B78D0), made over the install's tables and files. The
//! list is the one place the order of a creature's trees is kept: each clip a row names is the first tree's of it that
//! has the row.

use crate::scripting::install_data::InstallData;
use paragon_core::animation::trees::{AppearanceTrees, TreeSet};

/// Whether the install has a resource of this name (the test `LoadAppearanceTree` makes of a `_fem` tree, 0x006A1470).
pub(crate) fn has_resource(install: &paragon_assets::Index) -> impl Fn(&str) -> bool + '_ {
    |name| install.read(name).is_ok()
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
