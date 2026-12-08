use super::{APPLY, AppearanceTrees, REMOVE, TreeSet};
use crate::game::combat::combat_data::WeaponSet;
use crate::world::World;
use crate::world::game::Data;

/// bitm_base, table 6 (`CRules::GetString(6, base item, column, out)`).
pub(super) const TABLE_ITEMS: i32 = 6;

impl TreeSet {
    /// The trees' part of `CCCreature::UpdateWeaponTrees` (0x006A56B0), made at a draw (`equip`: the events EquipR and
    /// EquipL) or a sheathe (UnequipR and UnequipL, and the refresh `RefreshWieldedWeapons` makes after an item
    /// changes): the wield trees are moved in front of the appearance's CombatModelTree and OverlayTree, and at a
    /// sheathe those in front of the wield trees (`AnimBase::MoveTreeBefore` 0x00A60980, the tree first and the one it
    /// goes before second: 0x006A592B, 0x006A5969 and 0x006A5959). The moves are made whichever hand the event is of.
    pub fn update_weapon_trees(&mut self, equip: bool, a: &AppearanceTrees, wield: &WieldTrees) {
        if equip {
            self.move_tree_before(&wield.tree, &a.combat_model);
            self.move_tree_before(&wield.overlay, &a.overlay);
        } else {
            self.move_tree_before(&a.combat_model, &wield.tree);
            self.move_tree_before(&a.overlay, &wield.overlay);
        }
    }
}

/// An item's wield trees as bitm_base gives them (`CRules::GetString(6, base item, 0x8BF8FC78 WieldModel / 0x543CC507
/// WieldModelOverlay)`, `GetInt(.., 0xD5B0AE22 EquippableSlots)`): empty where the cell is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WieldModel {
    pub tree: String,
    pub overlay: String,
    pub equippable_slots: i32,
}

impl WieldModel {
    pub fn of(data: &dyn Data, base_item: i32) -> Self {
        let text = |column: &str| data.m2da_string(TABLE_ITEMS, column, base_item, "").unwrap_or_default();
        Self {
            tree: text("WieldModel"),
            overlay: text("WieldModelOverlay"),
            equippable_slots: data
                .m2da_int(TABLE_ITEMS, "EquippableSlots", base_item, "")
                .unwrap_or(0),
        }
    }
}

/// The wield trees `UpdateWeaponTrees` (0x006A56B0) moves: the weapon set record's (+4 and +0x20), and where one is
/// empty the main hand item's (0x006A5765, 0x006A5832: the item's WieldModel and WieldModelOverlay, taken where they
/// are not empty; 0x006A57C7, 0x006A5894). No item in the main hand leaves the name empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WieldTrees {
    pub tree: String,
    pub overlay: String,
}

impl WieldTrees {
    pub fn of(record: WeaponSet, main_hand: Option<&WieldModel>) -> Self {
        let (tree, overlay) = record.trees();
        let pick = |named: &str, item: Option<&str>| {
            if named.is_empty() {
                item.unwrap_or_default().to_owned()
            } else {
                named.to_owned()
            }
        };
        Self {
            tree: pick(tree, main_hand.map(|m| m.tree.as_str())),
            overlay: pick(overlay, main_hand.map(|m| m.overlay.as_str())),
        }
    }
}

/// What `CCCreature::ApplyWieldModelTrees` (0x006B78D0) does for an item: the trees it applies, each as
/// `ApplyAnimationTree(kind, tree, 0)` (0x006B5B30) in order, and whether it asks the body overlay's slot 0 at
/// [`crate::animation::body_overlay::BLEND`] (`s_wieldBodyOverlayWeight`; `SetBodyOverlayWeightSlot0` 0x006A6D90).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WieldApplied {
    pub trees: Vec<String>,
    pub ask_body_overlay: bool,
}

/// `CCCreature::ApplyWieldModelTrees` (0x006B78D0) for an item equipped (kind 0) or taken off (kind 2; the caller
/// applies `kind`): nothing for a creature that is not a humanoid (0x006B790E); otherwise the WieldModel tree where it
/// has a name (0x006B7950), then, where the item's EquippableSlots has bit 0x10 (0x006B79C0) the body overlay is asked
/// and the WieldModelOverlay tree is not applied, else that tree where it has a name (0x006B79DA).
pub fn apply_wield_model_trees(humanoid: bool, item: &WieldModel) -> WieldApplied {
    let mut applied = WieldApplied::default();
    if !humanoid {
        return applied;
    }
    if !item.tree.is_empty() {
        applied.trees.push(item.tree.clone());
    }
    if item.equippable_slots & 0x10 != 0 {
        applied.ask_body_overlay = true;
    } else if !item.overlay.is_empty() {
        applied.trees.push(item.overlay.clone());
    }
    applied
}

/// `CCCreature::RefreshWeaponStyleTrees` (0x006B8D40): for a humanoid whose chosen record differs from the stored one
/// (`CCCombatData` +0x1C), the old record's tree and overlay tree are removed (kind 2) and the new ones applied (kind
/// 0), in that order (the four `ApplyAnimationTree` calls); each as `(kind, tree)`. An empty name applies to nothing
/// (0x006B5B3E), so the none record's are left out here.
pub fn refresh_weapon_style_trees(humanoid: bool, stored: WeaponSet, chosen: WeaponSet) -> Vec<(i32, &'static str)> {
    if !humanoid || stored == chosen {
        return Vec::new();
    }
    let (old, new) = (stored.trees(), chosen.trees());
    [(REMOVE, old.0), (REMOVE, old.1), (APPLY, new.0), (APPLY, new.1)]
        .into_iter()
        .filter(|(_, tree)| !tree.is_empty())
        .collect()
}

/// `CCCreature::AddWeaponAnimationTrees(kind)` (0x006B8E70): the main hand item's WieldModel and WieldModelOverlay
/// (where it has names), then the weapon set record's tree and overlay tree, each as `ApplyAnimationTree(kind, tree,
/// 0)`.
pub fn add_weapon_animation_trees(record: WeaponSet, main_hand: Option<&WieldModel>) -> Vec<String> {
    weapon_tree_names(record, main_hand).map(str::to_owned).collect()
}

pub(super) fn weapon_tree_names(record: WeaponSet, main_hand: Option<&WieldModel>) -> impl Iterator<Item = &str> {
    let (tree, overlay) = record.trees();
    main_hand
        .into_iter()
        .flat_map(|m| [m.tree.as_str(), m.overlay.as_str()])
        .chain([tree, overlay])
        .filter(|t| !t.is_empty())
}

/// The creature's main hand item (slot 0 of its active set) as bitm_base names its wield trees; none for an empty hand.
fn main_hand_wield(world: &World, data: &dyn Data, creature: u32) -> Option<WieldModel> {
    let item = *world.holdings(creature)?.equipped.get(&0)?;
    let base = world.item(item)?.base_item;
    Some(WieldModel::of(data, base))
}

/// The wield trees `UpdateWeaponTrees` (0x006A56B0) moves for a creature now: its weapon set record's (`CCCombatData`
/// +0x1C), and its main hand item's where the record has none ([`WieldTrees::of`]).
pub fn wield_trees_of(world: &World, data: &dyn Data, creature: u32) -> WieldTrees {
    let record = world
        .creature(creature)
        .map_or_else(WeaponSet::default, |o| o.combat.weapon_set());
    WieldTrees::of(record, main_hand_wield(world, data, creature).as_ref())
}
