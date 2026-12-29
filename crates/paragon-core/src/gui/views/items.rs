//! Item, inventory, store, and equipment views.

use super::text::flag;

/// An item as the inventory movie reads it (`<token>.ID`, `.Name`, `.Icon`, ...): what `GetItemAttributes` (0x007141F0)
/// reads of the item through its getters, `GetDescription` (0x007141A0, the +0x51C text), `GetIconName` (0x00743990,
/// the +0x570 string) and `GetRuneSlotMask` (0x007532D0, +0x4D8).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemView {
    pub id: u32,
    pub tag: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub base_item: i32,
    pub stack: i32,
    pub cost: i32,
    pub unique: bool,
    pub damaged: i32,
    pub plot: bool,
    /// bitm_base's EquippableSlots, a mask of the equipment slots (`Item.EquippableSlots`).
    pub slots: i32,
    /// The item's MaterialType (a row of materialtypes).
    pub material: i32,
    /// Its `MaterialProgression` (item +0x50C, registered by `CCItem::RegisterDataTree` 0x007546F0 at 0x00754914).
    pub material_progress: i32,
    /// Its `SizeX` and `SizeY` (item +0x550, +0x560): `CItem::GetInventorySize` 0x00A66570 of its base item, set once
    /// by `CCItem::RegisterDataTree` (0x007546F0, the call at 0x0075473A and the sets at 0x00754771, 0x00754787).
    pub size: [i32; 2],
    /// Its ability (`AbilityID`, item +0x660), as the item holds it: 200000 (`NO_ITEM_ABILITY`) for none.
    pub ability: i32,
    /// Its row's StorePanel, which the inventory's category tabs filter by.
    pub panel: i32,
    /// Its template's InvSubgroup (item +0x5BC), which the lists' sort by type orders by (item_order.rs).
    pub sub_group: i32,
    pub irremovable: bool,
    /// Its trade state (item +0x5C0: 1 just bought from a store, 2 just sold to one), the store screen's prices read
    /// it.
    pub store_flag: i32,
    /// Item +0x620.
    pub newly_acquired: bool,
    /// Its `StackingGroupID` (item +0x600), which a list folds equal items by (item_list.rs); 0 for none.
    pub stacking_group: i32,
    /// Its `RecipeID` (item +0x670), a recipe's row of crafting_recipes.
    pub recipe: i32,
    /// The entry's `GroupSize` (`FilteredGroupedItemView::Entry` +0x68): how many items of a stacking group the list's
    /// entry stands for, set by item_list.rs; 0 on an item not listed.
    pub group_size: i32,
    /// The ability (item +0x660) and tag (+0xB8) the entry's `AbilityInstance` (`Entry` +0x78) is looked up by: the
    /// ones of the item of its group `Refresh` walked last (0x007FB9CB, after every item); set by item_list.rs.
    pub instance_key: (i32, String),
    /// A store holds it in infinite supply.
    pub infinite: bool,
    /// bitm_base's RuneSlots of its base item (item +0x4D8, `RuneSlotMask`, 0x007532D0): the equipment slots a rune
    /// fits.
    pub rune_mask: i32,
    /// Its rune slots (item +0x4BC, `RuneSlots`), each the rune in it or none.
    pub runes: Vec<Option<Self>>,
    /// Its item properties (item +0x680, rows of itemprps).
    pub properties: Vec<i32>,
    /// Their powers (item +0x69C), one for each of `properties`.
    pub powers: Vec<i32>,
    /// Item +0x640, `Indestructible`.
    pub indestructible: bool,
    /// Item +0x5D0, `DefaultAmmo`: the engine's made ammunition.
    pub default_ammo: bool,
    /// Detailed Stats `Set Bonus` section formatted for `tooltips.gfx` (`TooltipTheme::Dark`), read by
    /// `ItemUtils.SetupEquipableTooltip`; empty when Detailed Stats is disabled or the item is not part of a set.
    pub set_bonus_tooltip: String,
    /// Detailed Stats `Set Bonus` section formatted for `itemexamine.gfx` (`TooltipTheme::ItemExamine`), read by
    /// `ItemExamine.GetExamineText`; empty when Detailed Stats is disabled or the item is not part of a set.
    pub set_bonus_examine: String,
}

/// The container the loot panel shows (`Container.*`, `GUIInventory.ContainerView`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContainerView {
    pub id: u32,
    pub tag: String,
    pub name: String,
    /// The repository's item count (CCPlaceable +0x678), before filtering and grouping for the panel.
    pub inventory_count: usize,
    pub items: Vec<ItemView>,
    /// Whether the panel takes items put into it (`CanAddItemsToContainer`: not a body's or a chest OpenInventory shut
    /// to it).
    pub can_add: bool,
    /// `ContainerHasPlotItems` (`GUIInventory` +0x23C), set as the panel shows: every entry a plot item
    /// ([`crate::gui::panels::item_list::gui_inventory_on_show`]).
    pub has_plot_items: bool,
}

/// What the movies read of the paperdoll (`Paperdoll.CameraMode`, `Paperdoll.PaperCreature.*`). The store the store
/// screen shows (`Store`, the token OpenStoreMessage binds): its name, its mark-up and mark-down (in percent, which the
/// movie prices the items by) and what it holds, as the screen's category filter lists it.
#[derive(Clone, Debug, Default)]
pub struct StoreView {
    pub id: u32,
    pub name: String,
    pub markup: i32,
    pub markdown: i32,
    pub items: Vec<ItemView>,
}

#[derive(Clone, Debug, Default)]
pub struct PaperdollView {
    /// Character files listed by the creation screen (0x007BB090).
    pub seeded: Vec<crate::game_modes::chargen::gui_paperdoll::CharData>,
    pub camera_mode: i32,
    /// The picture of the figure's head, once there is one.
    pub portrait: Option<String>,
    /// The backdrop's tint (`PortraitProperties.PortraitTint`).
    pub tint: i32,
}

impl ItemView {
    /// One of the item's lists emptied (`ArrayFromText`, `Tree::clear_item_list`), here
    /// if the item is `id`'s and in each rune of it that is.
    pub fn clear_list(&mut self, id: u32, list: &str) {
        if self.id == id {
            match list {
                "Properties" => self.properties.clear(),
                "PropertyPowers" => self.powers.clear(),
                _ => self.runes.clear(),
            }
        }
        for rune in self.runes.iter_mut().flatten() {
            rune.clear_list(id, list);
        }
    }

    /// A path below the item's token: the members `CCItem::RegisterDataTree` (0x007546F0) names on the item's data
    /// tree, each the item's attribute as it holds it (the `AddMember` and `SetMemberName` pairs, 0x00754845 to
    /// 0x0075523C), and the object's own (ID, Tag, Name, ObjectID).
    pub fn field(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["ID" | "ObjectID"] => Some(self.id.to_string()),
            ["Tag"] => Some(self.tag.clone()),
            ["Name"] => Some(self.name.clone()),
            ["Description"] => Some(self.description.clone()),
            ["Icon"] => Some(self.icon.clone()),
            ["BaseItemID"] => Some(self.base_item.to_string()),
            ["StackSize"] => Some(self.stack.to_string()),
            ["Cost"] => Some(self.cost.to_string()),
            ["Unique"] => Some(flag(self.unique)),
            ["Damaged"] => Some(self.damaged.to_string()),
            ["MaterialType"] => Some(self.material.to_string()),
            ["EquippableSlots"] => Some(self.slots.to_string()),
            ["MaterialProgression"] => Some(self.material_progress.to_string()),
            ["SizeX"] => Some(self.size[0].to_string()),
            ["SizeY"] => Some(self.size[1].to_string()),
            ["StackingGroupID"] => Some(self.stacking_group.to_string()),
            // The attribute +0x660 itself (registered at 0x00754C48): an item with none holds 200000,
            // ITEM_ABILITY_INVALID (ItemUtils.as), from its template's load; any other value, 0 included, is read as it
            // is.
            ["AbilityID"] => Some(self.ability.to_string()),
            ["Irremovable"] => Some(flag(self.irremovable)),
            ["StoreFlag"] => Some(self.store_flag.to_string()),
            ["InfiniteStock"] => Some(flag(self.infinite)),
            ["RuneSlotMask"] => Some(self.rune_mask.to_string()),
            ["RecipeID"] => Some(self.recipe.to_string()),
            ["NewlyAcquired"] => Some(flag(self.newly_acquired)),
            ["Indestructible"] => Some(flag(self.indestructible)),
            ["DefaultAmmo"] => Some(flag(self.default_ammo)),
            ["SetBonus"] => Some(self.set_bonus_tooltip.clone()),
            ["ExamineSetBonus"] => Some(self.set_bonus_examine.clone()),
            // The two lists as the movies read them (ItemUtils.as: `GetNumMembers` of the list, then each member by its
            // index): the count, then a property's itemprps row or its power.
            ["Properties"] => Some(self.properties.len().to_string()),
            ["Properties", k] => self.properties.get(k.parse::<usize>().ok()?).map(i32::to_string),
            ["PropertyPowers"] => Some(self.powers.len().to_string()),
            ["PropertyPowers", k] => self.powers.get(k.parse::<usize>().ok()?).map(i32::to_string),
            ["RuneSlots"] => Some(self.runes.len().to_string()),
            // A slot: the rune's id, nothing for an empty one (the movie reads it as null).
            ["RuneSlots", k] => self
                .runes
                .get(k.parse::<usize>().ok()?)?
                .as_ref()
                .map(|r| r.id.to_string()),
            ["RuneSlots", k, rest @ ..] => self.runes.get(k.parse::<usize>().ok()?)?.as_ref()?.field(rest),
            _ => None,
        }
    }
}
