use super::weapons::add_weapon_animation_trees;
use super::{APPLY, LAST, TreeSet, WieldModel, WieldTrees};
use crate::game::combat::combat_data::WeaponSet;
use crate::tables::{abi_base, apr_base};
use crate::world::World;
use crate::world::game::Data;

/// The trees apr_base gives an appearance (`AppearanceEntry::Load` 0x00748370: +0xC ModelTree, +0x28 CombatModelTree,
/// +0x44 OverlayTree, +0x7C AmbientOverride), as the entry names them: the names `SetCombatTrees` (0x006A7F30) and
/// `UpdateWeaponTrees` (0x006A56B0) move, with no `_fem` change (`LoadAppearanceTree` 0x006A1470 puts a female's in the
/// set, the moves look for the entry's). An empty name is a column the row leaves empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppearanceTrees {
    pub model: String,
    pub ambient: String,
    pub movement: String,
    pub combat_model: String,
    pub combat_move: String,
    pub overlay: String,
    pub override_tree: String,
}

impl AppearanceTrees {
    /// The row's trees (apr_base, table 2); none read where the host has no table.
    pub fn of(data: &dyn Data, appearance: i32) -> Self {
        Self {
            model: apr_base::model_tree(data, appearance),
            ambient: apr_base::ambient_override(data, appearance),
            movement: apr_base::movement_tree(data, appearance).unwrap_or_default(),
            combat_model: apr_base::combat_model_tree(data, appearance).unwrap_or_default(),
            combat_move: apr_base::combat_move_tree(data, appearance).unwrap_or_default(),
            overlay: apr_base::overlay_tree(data, appearance),
            override_tree: apr_base::override_tree(data, appearance).unwrap_or_default(),
        }
    }

    /// `ScriptBackend::ForScript_IsHumanoid` (0x006A25A0), the gate of `RefreshWeaponStyleTrees` (0x006B8D40) and
    /// `ApplyWieldModelTrees` (0x006B78D0): the appearance is a combat humanoid. Read here as the data says it, the
    /// CombatModelTree naming `combat_humanoid` (`CAppearance::IsCombatHumanoid` 0x0069F030: the name
    /// searched with its case, as `combat_humanoid_look` does).
    pub fn is_combat_humanoid(&self) -> bool {
        // `wstring::find` at 0x0069F0B7 is case-sensitive: "Combat_Humanoid" is no combat humanoid.
        self.combat_model.contains("combat_humanoid")
    }
}

impl TreeSet {
    /// The trees of a model as `CCCreature::BuildModel` (0x006BDC70) loads them: `AnimBase::LoadAppearanceTree`
    /// (0x006A1470) for ModelTree (0x500976EC), AmbientOverride (0x367842F0), MovementTree (0xEB48D02A),
    /// CombatModelTree (0xDE80B418), CombatMoveTree (0x75F492EC), OverlayTree (0x4375DAC6) and OverrideTree
    /// (0xD56E6E09), in that order, each added after the last (`AddTree` 0x00A61B10, a tree already in the set not
    /// twice). A female's (gender 2) tree is its [`female_tree`](paragon_formats::anb::female_tree) where the install
    /// has it (`has_resource`), in the column's place. An empty column adds nothing; the first load of a creature has
    /// no earlier trees for the call to take out.
    pub fn for_appearance(a: &AppearanceTrees, female: bool, has_resource: &dyn Fn(&str) -> bool) -> Self {
        let mut set = Self::default();
        for (column, is_override) in [
            (&a.model, false),
            (&a.ambient, false),
            (&a.movement, false),
            (&a.combat_model, false),
            (&a.combat_move, false),
            (&a.overlay, false),
            (&a.override_tree, true),
        ] {
            if column.is_empty() {
                continue;
            }
            let fem = female
                .then(|| paragon_formats::anb::female_tree(column))
                .flatten()
                .filter(|name| has_resource(name));
            let chosen = fem.as_deref().unwrap_or(column);
            if is_override {
                set.add_override(chosen);
            } else {
                set.apply(APPLY, chosen, None);
            }
        }
        set
    }

    /// The trees' part of `CCCreature::SetCombatTrees` (0x006A7F30), for a creature whose appearance has a ModelTree
    /// and a CombatModelTree (0x006A8113's two tests; without them nothing moves). On: the CombatModelTree and the
    /// ModelTree change places where the ModelTree is first (`SwapTreesIfOutOfOrder(+0x28, +0xC)` 0x006A8171), the
    /// AmbientOverride goes last (`MoveTreeToPosition(+0x7C, 0x7FFFFFFF)` 0x006A81BC, when it has one), and each of the
    /// creature's active modes' BlendTree (`modes`, in the stats' list's order) goes first (0x006A823C), so the last
    /// mode is first. Off: the two change places where the CombatModelTree is first (`SwapTreesIfOutOfOrder(+0xC,
    /// +0x28)`), then the ModelTree goes first and the AmbientOverride in front of it (0x006A818B, 0x006A8194). A tree
    /// the set lacks moves nowhere.
    pub fn set_combat_trees(&mut self, on: bool, a: &AppearanceTrees, modes: &[String]) {
        if a.model.is_empty() || a.combat_model.is_empty() {
            return;
        }
        if on {
            self.swap_trees_if_out_of_order(&a.combat_model, &a.model);
            if !a.ambient.is_empty() {
                self.move_tree(&a.ambient, LAST);
            }
            for tree in modes.iter().filter(|t| !t.is_empty()) {
                self.move_tree(tree, 0);
            }
        } else {
            self.swap_trees_if_out_of_order(&a.model, &a.combat_model);
            self.move_tree(&a.model, 0);
            if !a.ambient.is_empty() {
                self.move_tree(&a.ambient, 0);
            }
        }
    }
}

/// The trees of a creature whose model was just built (`CCCreature::BuildModel` 0x006BDC70): the appearance's
/// ([`TreeSet::for_appearance`]), `SetCombatTrees` with its combat state (`IsInCombat`) and its modes, then for a
/// humanoid `RefreshWeaponStyleTrees` (the record unchanged from the stored one: nothing), `AddWeaponAnimationTrees(0)`
/// and `UpdateWeaponTrees(0, 0)`: the weapons sheathed, the appearance's trees in front of the wield trees.
pub fn built_trees(
    a: &AppearanceTrees,
    female: bool,
    has_resource: &dyn Fn(&str) -> bool,
    in_combat: bool,
    modes: &[String],
    record: WeaponSet,
    main_hand: Option<&WieldModel>,
) -> TreeSet {
    let mut set = TreeSet::for_appearance(a, female, has_resource);
    set.set_combat_trees(in_combat, a, modes);
    if a.is_combat_humanoid() {
        for tree in add_weapon_animation_trees(record, main_hand) {
            set.apply(APPLY, tree, None);
        }
        set.update_weapon_trees(false, a, &WieldTrees::of(record, main_hand));
    }
    set
}

/// The BlendTree of each of the creature's active modal abilities (`CCCreatureStats` +0xF8, the list `SetCombatTrees`
/// walks at 0x006A823C: abi_base's `BlendTree`), in the list's order; an empty name is kept out.
pub fn mode_trees(world: &World, data: &dyn Data, creature: u32) -> Vec<String> {
    world.creature(creature).map_or_else(Vec::new, |o| {
        o.modal
            .iter()
            .map(|&ability| abi_base::blend_tree(data, ability))
            .filter(|t| !t.is_empty())
            .collect()
    })
}
