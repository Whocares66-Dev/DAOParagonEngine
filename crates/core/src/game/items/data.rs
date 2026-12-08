//! Item templates and live item state (`ItemData`, `ItemProps`, `PropertyVfx`).

use super::{NO_ON_HIT_PROPERTY, can_use};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::script_variables::Locals;

/// An item template (`.uti`) as an item is made from it.
#[derive(Clone, Debug, Default)]
pub struct ItemTemplate {
    /// Its BaseItem, a row of bitm_base.
    pub base_item: i32,
    /// Its ModelVariation: a row of its base item's Variation_Worksheet (the item's +0x466).
    pub variation: i32,
    /// Its Material: a row of materialtypes (the item's MaterialType).
    pub material: i32,
    pub material_progress: i32,
    /// Its StackSize, 1 where it has none.
    pub stack: i32,
    pub tag: String,
    /// Its Cost, the field the template load reads into the item's +0x5B8 (0x007572D0).
    pub cost: i32,
    pub plot: bool,
    pub unique: bool,
    pub damaged: bool,
    pub heraldry: i32,
    /// Its AbilityID, -1 for none.
    pub ability: i32,
    /// Its Script, empty for none.
    pub script: String,
    /// Its VarTable.
    pub locals: Locals,
    /// Its PropertiesList: (PropertyID, PropertyPower), a row of itemprps and its power.
    pub properties: Vec<(i32, i32)>,
    /// Its OnHitEffectID and OnHitPower, the two ints the template load reads after CraftingRecipeID (0x00757638 with
    /// the default 200000, 0x00757652 with the default 0) and adds as one more property after the list's
    /// (`ItemData::of`): the id, then the power. Their labels are the strings at 0x00B1C840 and 0x00B1C834, data the
    /// load's code does not hold, so the install's reader (`item_template`, crates/data/src/install_data.rs)
    /// gives every template the reads' defaults, for which the load adds nothing.
    pub on_hit: (i32, i32),
    /// Its CraftingRecipeID: a recipe's row of crafting_recipes (the template load 0x007572D0 reads it at 0x0075760F
    /// into the item's +0x670, the data tree's `RecipeID`; DAOLib dev/ITEMS.md, 806d525; 0 where the template has
    /// none).
    pub crafting_recipe: i32,
    /// Its InvSubgroup (the template load reads it into the item's +0x5BC, 0x007572D0 at 0x0075741A; the inventory
    /// and store lists' "sort by type" orders by it, 0x007F8410): 0 where the template has none.
    pub sub_group: i32,
}

/// One of a creature template's items: its `.uti`, its slot (the entry's GFF3 struct ID, an `INVENTORY_SLOT_*`; 255 in
/// the backpack's list), its weapon set (SetNumber, -1 where absent), the entry's StackSize, Droppable, Stealable and
/// Infinite, each over the item's own where the entry has it (none where it has not: `CCItem::ReadEntryFields`
/// 0x00753710 reads each with the item's own value as the default).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateItem {
    pub resref: String,
    /// The entry's StackSize.
    pub stack: Option<i32>,
    pub slot: i32,
    pub set: i32,
    pub droppable: Option<bool>,
    pub stealable: Option<bool>,
    /// The entry's Infinite (a store's stock; the item's +0x650).
    pub infinite: Option<bool>,
}

/// A creature template's items: its Equip_ItemList and its ItemList (the backpack).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateItems {
    pub equipped: Vec<TemplateItem>,
    pub backpack: Vec<TemplateItem>,
}

/// An item's own values.
#[derive(Clone, Debug, PartialEq, bevy_ecs::component::Component)]
pub struct ItemData {
    pub base_item: i32,
    /// Its row of its base item's Variation_Worksheet (the item's +0x466).
    pub variation: i32,
    /// Its MaterialType, a row of materialtypes.
    pub material: i32,
    pub material_progress: i32,
    pub stack: i32,
    /// Who holds it, equipped or not; OBJECT_INVALID for no one.
    pub owner: u32,
    pub droppable: bool,
    pub stealable: bool,
    pub indestructible: bool,
    pub irremovable: bool,
    pub plot: bool,
    pub unique: bool,
    pub damaged: bool,
    /// The engine's made ammunition (item +0x5D0, DAOLib dev/COMBAT.md "A shot's projectile"): raises no inventory
    /// events, is never used up by a shot, is destroyed (not packed) where it is taken off, and is never saved.
    pub made: bool,
    /// The item's template could not be read, so its base item, variation and the rest of what the template gives are
    /// unknown: an add-in's items without the player's plain copy of the add-in (they are enciphered). The engine has
    /// no such item (an item is made from its template, and the save's item struct holds neither base item nor
    /// variation: `CCItem::LoadFromStruct` 0x00758340 reads the struct over an item `CreateFromTemplate` made); this
    /// reader keeps it in its slot or pack all the same, and a creature's looks leave it out
    /// (`creature::character::worn_items`).
    pub no_template: bool,
    pub heraldry: i32,
    /// The item's NewlyAcquired (+0x620): set when it is added to the party's inventory unless the global flags hold
    /// 0x40 (`CCParty` OnItemAdded 0x006313A0, DAOLib dev/ITEMS.md), cleared by the inventory screen
    /// (`GUIInventory::ClearNewlyAcquiredFlag` 0x00731B70). Not saved [I: no field of a save was found].
    pub newly_acquired: bool,
    /// What a store visit has done to it (item +0x5C0, `StoreFlag`): kept on the item, not per store, and not saved.
    pub store_mark: crate::game::store::StoreMark,
    /// Its Cost (+0x5A8, per unit): counted by `recalculate_cost` (0x00755430) from `base_cost`, the material, the
    /// properties and the runes, and kept as it is by a save's load.
    pub value: i32,
    /// The Cost of its template (+0x5B8, `BaseCost` in a save): what `value` is counted from.
    pub base_cost: i32,
    /// The template's InvSubgroup (+0x5BC), which the lists' sort by type reads; copied with the item (`CopyFrom`
    /// 0x007589D0), not saved.
    pub sub_group: i32,
    pub ability: i32,
    /// What a save keeps of the item beyond its template: kept as saved, not yet interpreted (issue #20).
    pub props: ItemProps,
    /// Its rune slots (the exe's +0x4BC, `RuneSlots` to the interface): each the id of the rune attached there, or
    /// OBJECT_INVALID for an empty one (the exe's -1); sized by the material's setter (runes.rs).
    pub runes: Vec<u32>,
    /// The creatures a use of the item (an item ability) holds a place for (+0x6EC): made at a use's pending step
    /// (`CCItem::AddReservationIfAbsent` 0x007A83C0) and let go at its end (0x006AEC10 and the end handler 0x00746BA0),
    /// so that a stack is not used by more creatures than it has items; not saved.
    pub reservations: Vec<u32>,
    /// The visual effects its properties put on it (effects/property_vfx.rs); saved as ItemPropertyVFXID (1018) and the
    /// current property (16233, 16234).
    pub property_vfx: PropertyVfx,
}

/// The item's property visuals as the engine keeps them (`CCItem` +0x6CC, +0x6D8, +0x6DC): the id of the visual effect
/// each property put on its holder (parallel to the properties, -1 for none), and the one on-hit property whose visual
/// is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertyVfx {
    pub effects: Vec<i32>,
    /// The `itemprps` row of the property shown (+0x6D8, 200000 for none: the default `InitDefaults` 0x00752E90 gives).
    pub current: i32,
    /// Its power (+0x6DC).
    pub power: i32,
}

impl Default for PropertyVfx {
    fn default() -> Self {
        Self {
            effects: Vec::new(),
            current: crate::game::effects::property_vfx::NO_PROPERTY_VFX,
            power: 0,
        }
    }
}

/// An item's properties (ItemProperties, their powers and effect ids), the crafting recipe and the infinite flag: the
/// lists of the engine's item object, kept so that a save written again holds them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemProps {
    pub properties: Vec<i32>,
    pub powers: Vec<i32>,
    pub property_effects: Vec<i32>,
    pub crafting_recipe: i32,
    pub infinite: bool,
    /// The item's `StackingGroupID` (+0x600), the y of its Position in a container's list (`ItemContainer::Save`
    /// 0x00761D10 writes it, `InsertItem` 0x007CAC30 sets it back): kept as a save has it. In play a new place in a
    /// list is given the last entry's group plus 1, or 1 in an empty list (`ListItemLocation::FindLocationFor`
    /// 0x007CA5E0, stored by `AddAt` 0x007CAC30: `inventory.rs`'s `ListPlace::End`). The exe holds it as an unsigned
    /// int (the save's y cut to one, `ListItemLocation::PositionToLocation` 0x007CA6C0); a save's whole values read the
    /// same as this float.
    pub stacking_group: f32,
}

impl ItemData {
    pub fn of(t: &ItemTemplate) -> Self {
        // The template's list goes through the same appender as AddItemProperty (`CCItem::AddProperty` 0x00756800,
        // called by the template load `CCItem::ReadFields` 0x007572D0 at 0x007577A8 and 0x007577D3; ITEMS.md), which
        // refuses an id the item has. The load adds every entry whose id and power are not -1 (0x007577A0): a power of
        // 0 stays, as the origins' armour's ignore-requirements property (10000, power 0) has it. The command's own
        // filter (an id and a power above 0) is not the load's. After the list's entries the load adds one more
        // property, the template's on-hit id and power, where the id is not 200000 and the power is above 0
        // (0x00757657, 0x0075766D), through the same appender (0x007577D3), with no -1 test of its own. It does so
        // inside the PropertiesList's branch (0x0075768E): every item template of the install has the list, so a
        // template without one is not told apart here.
        let on_hit = (t.on_hit.0 != NO_ON_HIT_PROPERTY && t.on_hit.1 > 0).then_some(t.on_hit);
        let max_props = t.properties.len() + usize::from(on_hit.is_some());
        let mut properties = Vec::with_capacity(max_props);
        let mut powers = Vec::with_capacity(max_props);
        for &(id, power) in t.properties.iter().filter(|p| p.0 != -1 && p.1 != -1).chain(&on_hit) {
            if !properties.contains(&id) {
                properties.push(id);
                powers.push(power);
            }
        }
        Self {
            base_item: t.base_item,
            variation: t.variation,
            material: t.material,
            material_progress: t.material_progress,
            stack: t.stack.max(1),
            owner: OBJECT_INVALID,
            // The template load reads Droppable with the default 0 (`CCItem::ReadFields` 0x007572D0 at its `Droppable`
            // read, no `.uti` of the install holds the field): whatever makes an item says whether it is droppable.
            droppable: false,
            stealable: false,
            indestructible: false,
            irremovable: false,
            plot: t.plot,
            unique: t.unique,
            damaged: t.damaged,
            made: false,
            no_template: false,
            heraldry: t.heraldry,
            newly_acquired: false,
            store_mark: crate::game::store::StoreMark::Unmarked,
            value: t.cost,
            base_cost: t.cost,
            sub_group: t.sub_group,
            // `CCItem::ReadFields` (0x007572D0) reads AbilityID over the item's own (`InitDefaults`' 200000) and gives
            // a negative one 200000 (`JGE` 0x007575ED, 0x007575EF): a template's item never has a negative ability.
            ability: if t.ability < 0 {
                can_use::NO_ITEM_ABILITY
            } else {
                t.ability
            },
            props: ItemProps {
                property_effects: vec![-1; properties.len()],
                properties,
                powers,
                crafting_recipe: t.crafting_recipe,
                ..ItemProps::default()
            },
            runes: Vec::new(),
            reservations: Vec::new(),
            property_vfx: Default::default(),
        }
    }
}
