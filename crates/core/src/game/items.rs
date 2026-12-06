//! Script functions of items (dev/plan.md, workstream 3), and items as the engine keeps them
//! (DAOLib dev/ITEMS.md, read in the exe by lib-agent-2): objects of the world of type Item, each
//! made from its template (`.uti`), held by a creature (equipped, by slot and weapon set, or in its
//! backpack), a placeable or a store. Equipping adds the item's stats (itemstats × materialrules)
//! to the creature's property modifiers and runs EVENT_TYPE_EQUIP on it at once; unequipping takes
//! them off and runs UNEQUIP. A creature's template items come with `LoadItemsFromTemplate` and
//! `give_template_items`.
//!
//! The party has one inventory (DAOLib dev/script_commands/inventory.md): every member of the party pool's
//! backpack, plot items and purse are the party object's (`World::pack_of`), held once; equipment stays on
//! each creature. A creature outside the pool, a placeable and a store keep their own.
//!
//! `CItem::GetInventorySize` 0x00A66570 is [`get_inventory_size`] (bitm_base's InvSlotWidth and InvSlotHeight, -1
//! where none; the table has 1x1, 2x1, 2x2 and 2x3 rows) for the item's data tree (`CCItem::RegisterDataTree` 0x007546F0, the
//! call at 0x0075473A), published as its `SizeX` and `SizeY` (`ItemView::size`). Whether the inventory movie reads them is the movie's
//! (INFERRED: 0x0075473A, it does not, observed by Eluvian's `gui` tool on the item's data tree). `ListItemLocation::ReAddItem` 0x007CA770 (a backpack's slot) takes an item out and
//! adds it again with the inventory flags 0x46 (no events, no alert, no new mark): `set_material` does it (SetItemMaterialType 0x00756540).
//!
//! An item's own properties (the `.uti`'s PropertiesList, AddItemProperty) are item_props.rs's. An item's heraldry is
//! kept (SetItemHeraldry); the model it repaints is the host's.

use crate::game::Game;
use crate::scripting::delivery::through_functions;

pub mod can_use;
pub(crate) mod equipment;
pub(crate) mod inventory;
pub(crate) mod item_props;
pub mod loot;
pub mod model_object;
pub(crate) mod owner_told;
pub mod runes;
pub mod saved;
pub(crate) mod script_commands;
pub(crate) mod stacking;
pub(crate) mod worth;

#[cfg(test)]
pub(crate) mod contract_tests;
pub mod list_item_location;
pub mod money;
#[cfg(test)]
mod property_visuals_tests;
pub mod purse;
#[cfg(test)]
mod tests;

pub(crate) use inventory::NO_ITEM_LIMIT;

use crate::scripting::value::OBJECT_INVALID;
use crate::tables::{bitm_base, itemstatdefines, itemstats, materialrules, materialtypes};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::MODIFIER;
use crate::world::state::script_variables::Locals;

/// `CItem::GetInventorySize` (0x00A66570): the base item's slot width and height in the inventory's grid.
pub fn get_inventory_size(tables: &dyn Data, base_item: i32) -> [i32; 2] {
    [
        bitm_base::inv_slot_width(tables, base_item),
        bitm_base::inv_slot_height(tables, base_item),
    ]
}

/// script.ldf's `INVENTORY_SLOT_*` the engine treats apart.
pub const SLOT_MAIN: i32 = 0;
pub const SLOT_OFFHAND: i32 = 1;
pub const SLOT_RANGEDAMMO: i32 = 2;
pub const SLOT_BITE: i32 = 13;
/// script.ldf's `INVENTORY_SLOT_CHEST`.
pub(crate) const SLOT_CHEST: i32 = 4;
pub const SLOT_INVALID: i32 = 255;

/// The slots each weapon set has its own of (the rest are the creature's whatever the set).
const WEAPON_SLOTS: [i32; 3] = [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO];

/// The ids of bitm_base and materialtypes by the names other areas know them: each is its declaration's
/// ([`crate::tables`]).
pub(crate) use crate::tables::bitm_base::ID as BITM_BASE;
pub use crate::tables::materialtypes::ID as MATERIAL_TYPES;

/// `GUIInventory::HandleMessage_ClearNewlyAcquiredFlagMessage` (0x00731B70): the item's NewlyAcquired off (0x00731BC3), and,
/// where it is in one of the party inventory's two lists, the same of every item of that list with the same
/// `StackingGroupID` (+0x600) as its own: the backpack's (the inventory's +0x8, 0x00731BF5) or the plot items' (+0x18,
/// 0x00731C9D). The list an item is in is [`inventory::InventoryList::of`]'s, plot before copper (`Inventory::FindLocationFor`
/// 0x0073F710). An item anywhere else (worn, in the money's location, elsewhere) is the only one cleared, and an id that is
/// not an item's (`GetItemById` 0x005D5870) clears nothing.
///
/// Left: the handled answer (AL = 1, 0x00731D41), which Paragon's caller gives itself; the `ItemIteratorHandle` (0x00731C07),
/// the exe's way of walking a list; and the group's compare as 32 bits (0x00731C4D), the same as the f32's `==` for the
/// whole numbers the groups are.
pub fn clear_newly_acquired(world: &mut World, item: u32) {
    use inventory::InventoryList;
    let Some(i) = world.item(item) else {
        return;
    };
    let (group, own_list) = (i.props.stacking_group, InventoryList::of(i));
    let party = world.party();
    let in_party_lists = i.owner == party && own_list != InventoryList::Money;
    let mut ids = vec![item];
    if in_party_lists {
        ids.extend(world.backpack(party).iter().copied());
    }
    for id in ids {
        if let Some(i) = world.item_mut(id)
            && (id == item || (InventoryList::of(i) == own_list && i.props.stacking_group == group))
        {
            i.newly_acquired = false;
        }
    }
}

/// script.ldf's `EVENT_TYPE_*` of items, declared in [`crate::scripting::event_types`].
pub(crate) const EVENT_INVENTORY_ADDED: i32 = crate::scripting::event_types::inventory_added::KIND;
pub(crate) const EVENT_INVENTORY_REMOVED: i32 = crate::scripting::event_types::inventory_removed::KIND;
const EVENT_EQUIP: i32 = crate::scripting::event_types::equip::KIND;
pub(crate) const EVENT_UNEQUIP: i32 = crate::scripting::event_types::unequip::KIND;

/// The bits of the engine's global item flags (0x00C371B4) the item code reads (DAOLib dev/ITEMS.md, "Taking loot"):
/// no inventory events, no "Items received" alert, `Backpack::CanAdd` skipped, the `CanAdd` and `CanRemove` wrappers
/// skipped, and the events delivered at once.
pub(crate) const NO_EVENTS: u32 = 0x2;
/// Bit 0 of the global item flags: `ItemLocation::Add` (0x00762240, the test at 0x0076231D on the flags' low byte) skips both
/// merges, the occupant's and the iterator's, and places the item as its own entry.
pub(crate) const NO_MERGE: u32 = 0x1;
pub(crate) const NO_ALERT: u32 = 0x4;
pub(crate) const NO_CAN_ADD: u32 = 0x10;
/// Bit 3 of the global item flags, which `ItemLocation::AddItemTo` (0x00762B90) sets around its add (`g_inventoryFlags | 8`) and
/// `ItemLocation::MoveItemToSlot` (0x00762C40) around its move (0x00762CA2); no rule ported reads it.
pub(crate) const ADD_ITEM_TO: u32 = 0x8;

/// `ItemLocation::AddItemTo` (0x00762B90): the item placed in `to`'s inventory with the global item flags |= 8 around the add
/// ([`ADD_ITEM_TO`], read by no rule ported), so an item that can stack merges onto what is there. No `can_add` test of its own: the
/// caller's flags say (0x10 skips it); what does not fit is placed. The store's close (0x007EC8B0) adds each item it took out so, under
/// the flags 0x10 (its calls at 0x007ECD6D and 0x007ECE33).
pub(crate) fn add_item_to(game: &mut Game<'_>, item: u32, to: u32) -> bool {
    crate::game::items::inventory::with_flags(game, ADD_ITEM_TO, |game| {
        crate::game::items::inventory::add_item(game, item, to)
    })
}
pub(crate) const NO_WRAPPER_CHECK: u32 = 0x100;
/// The party's OnItemAdded does not mark the item newly acquired.
pub(crate) const NO_NEW_MARK: u32 = 0x40;
pub(crate) const DELIVER_NOW: u32 = 0x400;
/// No ammunition is made (`MakeAmmunition` 0x006A0750 returns at once, test at 0x006A0780); the weapon-set switch sets
/// 0x202 (DAOLib dev/ITEMS.md).
pub(crate) const NO_AMMO: u32 = 0x200;

/// Bit 7 of the global inventory flags, which `CCCreature::OnItemEquipped` (0x006C16E0) hands the EQUIP event as its int 1
/// (0x006C194B); `OnItemUnequipped` (0x006C19F0) gives UNEQUIP no int 1. The inventory screen's equip sets it
/// ([`equip_item_gui`]).
pub(crate) const EQUIP_EVENT_FLAG: u32 = 0x80;
/// Bit 5 of the global inventory flags, which `ItemPossessor::RaiseInventoryRemovedEvent` (0x00763240) hands the
/// INVENTORY_REMOVED event as its flag 0 (`SetFlag(0, flags >> 5 & 1)`, 0x00763301..0x00763311); a creature's takes set
/// it (the flags 0x424, `CCCreature::HandleMessage` 0x006A1FD0 at 0x006A7184).
pub(crate) const REMOVED_EVENT_FLAG: u32 = 0x20;

/// script.ldf's `GET_ITEMS_OPTION_*`.
pub(crate) const OPTION_BACKPACK: i32 = 0;
pub(crate) const OPTION_EQUIPPED: i32 = 2;

/// The on-hit property id of a template that has none: the default of the template load's read (`PUSH 0x30d40` at
/// 0x00757626 in `CCItem::ReadFields` 0x007572D0) and the id it adds no property for (`CMP EBX, 0x30d40` at 0x00757657).
pub const NO_ON_HIT_PROPERTY: i32 = 200_000;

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
    /// into the item's +0x670, the data tree's `RecipeID`; DAOLib dev/ITEMS.md, 806d525; 0 where the template has none).
    pub crafting_recipe: i32,
    /// Its InvSubgroup (the template load reads it into the item's +0x5BC, 0x007572D0 at 0x0075741A; the inventory
    /// and store lists' "sort by type" orders by it, 0x007F8410): 0 where the template has none.
    pub sub_group: i32,
}

/// One of a creature template's items: its `.uti`, its slot (the entry's GFF3 struct ID, an
/// `INVENTORY_SLOT_*`; 255 in the backpack's list), its weapon set (SetNumber, -1 where absent),
/// the entry's StackSize, Droppable, Stealable and Infinite, each over the item's own where the entry has it (none where
/// it has not: `CCItem::ReadEntryFields` 0x00753710 reads each with the item's own value as the default).
#[derive(Clone, Debug, Default, PartialEq)]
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
#[derive(Clone, Debug, Default, PartialEq)]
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
    /// unknown: an add-in's items without the player's plain copy of the add-in (they are enciphered). The engine has no such
    /// item (an item is made from its template, and the save's item struct holds neither base item nor variation:
    /// `CCItem::LoadFromStruct` 0x00758340 reads the struct over an item `CreateFromTemplate` made); this reader keeps it
    /// in its slot or pack all the same, and a creature's looks leave it out (`creature::character::worn_items`).
    pub no_template: bool,
    pub heraldry: i32,
    /// The item's NewlyAcquired (+0x620): set when it is added to the party's inventory unless the global flags hold 0x40
    /// (`CCParty` OnItemAdded 0x006313A0, DAOLib dev/ITEMS.md), cleared by the inventory screen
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
    /// (`CCItem::AddReservationIfAbsent` 0x007A83C0) and let go at its end (0x006AEC10 and the end handler 0x00746BA0), so that a
    /// stack is not used by more creatures than it has items; not saved.
    pub reservations: Vec<u32>,
    /// The visual effects its properties put on it (effects/property_vfx.rs); saved as ItemPropertyVFXID (1018) and the current property (16233, 16234).
    pub property_vfx: PropertyVfx,
}

/// The item's property visuals as the engine keeps them (`CCItem` +0x6CC, +0x6D8, +0x6DC): the id of the visual effect each
/// property put on its holder (parallel to the properties, -1 for none), and the one on-hit property whose visual is shown.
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

/// An item's properties (ItemProperties, their powers and effect ids), the crafting recipe and the infinite flag: the lists
/// of the engine's item object, kept so that a save written again holds them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemProps {
    pub properties: Vec<i32>,
    pub powers: Vec<i32>,
    pub property_effects: Vec<i32>,
    pub crafting_recipe: i32,
    pub infinite: bool,
    /// The item's `StackingGroupID` (+0x600), the y of its Position in a container's list (`ItemContainer::Save` 0x00761D10
    /// writes it, `InsertItem` 0x007CAC30 sets it back): kept as a save has it. In play a new place in a list is given the
    /// last entry's group plus 1, or 1 in an empty list (`ListItemLocation::FindLocationFor` 0x007CA5E0, stored by
    /// `AddAt` 0x007CAC30: `inventory.rs`'s `ListPlace::End`). The exe holds it as an unsigned int (the save's y cut to
    /// one, `ListItemLocation::PositionToLocation` 0x007CA6C0); a save's whole values read the same as this float.
    pub stacking_group: f32,
}

impl ItemData {
    pub fn of(t: &ItemTemplate) -> Self {
        // The template's list goes through the same appender as AddItemProperty (`CCItem::AddProperty` 0x00756800, called by
        // the template load `CCItem::ReadFields` 0x007572D0 at 0x007577A8 and 0x007577D3; ITEMS.md), which refuses an id the
        // item has. The load adds every entry whose id and power are not -1 (0x007577A0): a power of 0 stays, as the origins'
        // armour's ignore-requirements property (10000, power 0) has it. The command's own filter (an id and a power above 0)
        // is not the load's.
        // After the list's entries the load adds one more property, the template's on-hit id and power, where the id is
        // not 200000 and the power is above 0 (0x00757657, 0x0075766D), through the same appender (0x007577D3), with no
        // -1 test of its own. It does so inside the PropertiesList's branch (0x0075768E): every item template of the
        // install has the list, so a template without one is not told apart here.
        let mut properties: Vec<(i32, i32)> = Vec::new();
        let on_hit = (t.on_hit.0 != NO_ON_HIT_PROPERTY && t.on_hit.1 > 0).then_some(t.on_hit);
        for p in t.properties.iter().filter(|p| p.0 != -1 && p.1 != -1).chain(&on_hit) {
            if !properties.iter().any(|q| q.0 == p.0) {
                properties.push(*p);
            }
        }
        Self {
            base_item: t.base_item,
            variation: t.variation,
            material: t.material,
            material_progress: t.material_progress,
            stack: t.stack.max(1),
            owner: OBJECT_INVALID,
            // The template load reads Droppable with the default 0 (`CCItem::ReadFields` 0x007572D0 at its `Droppable` read, no
            // `.uti` of the install holds the field): whatever makes an item says whether it is droppable.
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
            // `CCItem::ReadFields` (0x007572D0) reads AbilityID over the item's own (`InitDefaults`' 200000) and gives a
            // negative one 200000 (`JGE` 0x007575ED, 0x007575EF): a template's item never has a negative ability.
            ability: if t.ability < 0 {
                can_use::NO_ITEM_ABILITY
            } else {
                t.ability
            },
            props: ItemProps {
                property_effects: vec![-1; properties.len()],
                properties: properties.iter().map(|p| p.0).collect(),
                powers: properties.iter().map(|p| p.1).collect(),
                crafting_recipe: t.crafting_recipe,
                ..ItemProps::default()
            },
            runes: Vec::new(),
            reservations: Vec::new(),
            property_vfx: Default::default(),
        }
    }
}

/// `CCItem::EventHandler` (0x00753B10), the item's own part of the engine's destroy event 0xB: a destroyable item that has a
/// possessor is first taken from it (`ForScript_RemoveItem(item, -1)` 0x00762100: UNEQUIP where it was worn, INVENTORY_REMOVED
/// to its holder), and only then does `CCObject::EventHandler` (0x00698A50) destroy it (`World::next_due_event`). The caller has
/// made the destroyable test.
pub(crate) fn remove_before_destroy(world: &mut World, item: u32) {
    if world
        .get(item)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Item)
    {
        world.with_installed_tables(|f| crate::game::items::inventory::take_item(&mut f.game, item));
    }
}

/// An item destroyed leaves whoever held it: out of its slot or inventory, and where it was worn in the active set what
/// its stats add taken off its wearer's modifiers, worked out again as `ApplyItemStats` (0x0071B3C0) at the scale -1
/// works them out, with the installed tables (World::destroy, which has no scripts to tell).
pub(crate) fn release(world: &mut World, id: u32, tag: &str, item: &ItemData) {
    let Some(owner) = world.holdings_mut(item.owner) else {
        return;
    };
    let worn = owner.equipped.values().any(|i| *i == id);
    owner.equipped.retain(|_, i| *i != id);
    owner.weapon_sets.retain(|_, i| *i != id);
    let was_packed = owner.inventory.contains(&id);
    owner.inventory.retain(|i| *i != id);
    if was_packed && item.owner == world.party() {
        crate::game::party::item_abilities::remove_item_ability_from_members(world, id, item.ability, tag);
    }
    if !worn {
        return;
    }
    let stats = world.with_tables(|d| d.map_or_else(Vec::new, |d| stats_of(d, item.base_item, item.material)));
    let Some(owner) = world.properties_mut(item.owner) else {
        return;
    };
    for (p, v) in stats {
        owner.add(p, MODIFIER, -v);
    }
}

/// A creature's active weapon set (`SwitchWeaponSet`'s, combat.rs), 0 until switched.
pub(crate) fn active_set(world: &World, creature: u32) -> i32 {
    world.creature(creature).map_or(0, |o| o.gear.active_weapon_set)
}

/// A creature's weapon set switched as `CommandSwitchWeaponSet`'s sub-action 22 does it
/// (the handler `CSSubActionHandler::SwitchWeaponSet` 0x007A1ED0, which does nothing, -3, for an owner that is not a creature, else
/// `CCCreature::ForScript_SwitchWeaponSet` 0x006A8FA0, commands.md): -1 the next set after the
/// active one, a set past the creature's two (compared unsigned) nothing. With the caller's scripts and
/// tables, so the switch's UNEQUIP and EQUIP reach the creature's script: player_core's handlers take a
/// conditioned mode off and put the item set's bonus on (#321).
pub fn switch_weapon_set(game: &mut Game<'_>, creature: u32, set: i32) {
    let next = if set == -1 {
        (active_set(game.world, creature) + 1) % SETS
    } else {
        set
    };
    if (next as u32) < SETS as u32 {
        crate::game::items::equipment::switch_weapon_set(game, creature, next);
    }
}

/// How many weapon sets a creature has.
const SETS: i32 = 2;

/// The set a set number names: a number not below the count (-1 included) is the active set (the lookup 0x00797C00,
/// `Equipment` 0x00797AA0).
fn resolve_set(world: &World, creature: u32, set: i32) -> i32 {
    if (0..SETS).contains(&set) {
        set
    } else {
        active_set(world, creature)
    }
}

/// What an object holds in a slot of a weapon set, `Equipment::GetItemAt` (0x00797C00): a set not below the count (compared
/// unsigned, -1 included, 0x00797C13) is the active one (+0x10, 0x00797C18); the active set's slots are the live ones (+0x24,
/// `ItemLocation::GetItemAt` at 0x00797C2F), any other set's are that set's own storage (+0x48, `SlotItemLocation::ItemIn` at
/// 0x00797C5E), which has the three weapon slots alone (`EquipmentSet` 0x0080D390), so any other slot of it holds nothing.
fn in_slot(world: &World, creature: u32, slot: i32, set: i32) -> Option<u32> {
    let o = world.holdings(creature)?;
    if set == active_set(world, creature) || !(0..SETS).contains(&set) {
        o.equipped.get(&slot).copied()
    } else {
        o.weapon_sets.get(&(set, slot)).copied()
    }
}

/// What a creature holds in its active set's main and off hands, each by bitm_base's `Type` and whether its
/// `EquippableSlots` is 1, the main hand's bit alone (`CItem::IsTwoHanded`, 0x00A664C0); none for an empty hand. Over the
/// world and the tables alone.
pub(crate) fn hands_of(world: &World, tables: &dyn Data, creature: u32) -> (Option<(i32, bool)>, Option<(i32, bool)>) {
    let set = active_set(world, creature);
    let of = |slot| {
        let item = in_slot(world, creature, slot, set)?;
        let base = world.item(item)?.base_item;
        Some((
            bitm_base::type_(tables, base),
            bitm_base::equippable_slots(tables, base) == 1,
        ))
    };
    (of(SLOT_MAIN), of(SLOT_OFFHAND))
}

/// The hands' `Type`s (0 for an empty hand) and whether the main hand's item is two-handed: the use conditions' read
/// (combat.rs).
pub(crate) fn hand_types(world: &World, tables: &dyn Data, creature: u32) -> (i32, i32, bool) {
    let (main, off) = hands_of(world, tables, creature);
    (
        main.map_or(0, |h| h.0),
        off.map_or(0, |h| h.0),
        main.is_some_and(|h| h.1),
    )
}

/// `GetItemStat` (`ForScript_GetItemStat` 0x00753CE0): itemstats at the base item's row, the stat's column (itemstatdefines' Label, the column
/// `CCItem::GetStatColumnHash` 0x007530A0 names: the Label lowercased),
/// times materialrules at the material's row (materialtypes' Material) and the same column; a
/// multiplier of 0 or less, or none, counts as 1.
pub(crate) fn stat_of(tables: &dyn Data, base_item: i32, material_type: i32, stat: i32) -> f32 {
    let label = itemstatdefines::label(tables, stat);
    let value = itemstats::stat(tables, &label, base_item);
    let material = material_type_material(tables, material_type);
    // Any material but 0 asks materialrules (0x00753D33: `JZ` skips only 0).
    let factor = if material != 0 {
        materialrules::stat(tables, &label, material)
    } else {
        NO_FACTOR
    };
    value * if factor > 0.0 { factor } else { NO_FACTOR }
}

/// The factor a stat is counted with where its material's rule gives none, or one at or below 0
/// (`ForScript_GetItemStat` 0x00753CE0; `CCCreatureStats::ApplyItemStats` 0x0071B3C0, `FCOMP` at 0x0071B573).
const NO_FACTOR: f32 = 1.0;

/// `CCItem::GetMaterialTypeMaterial` (0x00753C90): the materialrules row of an item's material, materialtypes'
/// `Material`; 0 where the row or the cell is absent (the local is 0 before the read). Its callers' material rule:
/// the requirements (`CCItem::GetRequirement` 0x00755270), the rune slots (`CCItem::GetRuneSlotCount` 0x00753D90),
/// `ForScript_GetItemStat` 0x00753CE0 and `CCCreatureStats::ApplyItemStats` 0x0071B3C0, which read the cell holding 0
/// too. `CCItem::RecalculateCost` 0x00755430 holds 1 (worth.rs).
pub(crate) fn material_type_material(tables: &dyn Data, material_type: i32) -> i32 {
    materialtypes::material(tables, material_type).unwrap_or(0)
}

/// The stats an item adds to its wearer's properties at the scale 1, as `CCCreatureStats::ApplyItemStats` (0x0071B3C0)
/// works them out: by (property, amount), one for each itemstatdefines row (in row order) whose CreatureProp is not 0
/// (`JZ` at 0x0071B4D2: a negative one counts), an amount of 0 kept (its `AddModifier` is made all the same). The amount is
/// itemstats at the base item's row, the column the row's Label lowercased names (0 where it cannot be read, or the row
/// has no Label), times materialrules at the row of materialtypes' Material for the item's material (0 where it cannot be
/// read, and row 0 is asked too: no test of it, unlike `GetItemStat`'s) and the same column: a multiplier that cannot be
/// read is 1 (stored before the read, 0x0071B555), and one at or below 0 is made 1 (`FCOMP`, `TEST AH,1` at 0x0071B573).
///
/// The rows are the table's own, by index (its count, slot +0x14 at 0x0071B474). The exe ends the call where any of the
/// four tables is missing (0x0071B449..0x0071B467), which the install never is; a `Data` that answers no row count (not
/// the install's) is asked for rows 0 to 12 instead, the shipped itemstatdefines' ids.
pub(crate) fn stats_of(tables: &dyn Data, base_item: i32, material_type: i32) -> Vec<(i32, f32)> {
    let ids = itemstatdefines::ids(tables).unwrap_or_else(|| (0..=12).collect());
    let material = material_type_material(tables, material_type);
    ids.into_iter()
        .filter_map(|stat| {
            let property = itemstatdefines::creature_prop(tables, stat);
            if property == 0 {
                return None;
            }
            let label = itemstatdefines::label(tables, stat).to_ascii_lowercase();
            let value = itemstats::stat(tables, &label, base_item);
            let factor = materialrules::stat(tables, &label, material);
            let factor = if factor <= 0.0 { NO_FACTOR } else { factor };
            Some((property, factor * value))
        })
        .collect()
}

/// Gives a creature its template's items as its spawn does (the exe's template load calls the
/// same as `LoadItemsFromTemplate` with bReplaceInventory): the equipped ones in their slots and
/// the backpack's. `utc` is the template's resref, with or without ".utc"; nothing where the
/// functions have no data or the template is not there.
pub fn give_template_items(game: &mut Game<'_>, creature: u32, utc: &str) {
    crate::game::items::inventory::load_items_from_template(game, creature, utc, true);
}

/// Gives a placeable its template's items as its load does: the template's `ItemList` read by the same
/// list loader as a creature's backpack (0x00761ec0, called from `CCPlaceable`'s load of a GFF struct,
/// 0x007503a0, whose own StackSize, Droppable and Stealable the item takes), before its SPAWN. A load
/// from a save does not call this: the save's inventory is the placeable's. `utp` is the template's
/// resref, with or without ".utp". The interactive byte is as it was before the items (`CCPlaceable::ReadFields` 0x00750370
/// keeps +0x42C around `LoadItemsFromTemplate`), though each item's add makes the placeable interactive.
pub fn give_placeable_items(game: &mut Game<'_>, placeable: u32, utp: &str) {
    let kept = game.world.standing(placeable).map(|o| o.interaction.interactive);
    crate::game::items::inventory::load_placeable_items(game, placeable, utp);
    if let (Some(kept), Some(o)) = (kept, game.world.standing_mut(placeable)) {
        o.interaction.interactive = kept;
    }
}

/// What an equip or unequip from the interface asks of the host: whether it was done, and the `sound_gui` row to play
/// as `PlayGUISound(row, "Click")` (`None` where no sound plays), and whether the inventory movie flashes its full overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuiItemMove {
    pub done: bool,
    pub sound_row: Option<i32>,
    pub flash_full: bool,
}

/// The `sound_gui` row of an equip (`CCCreature::HandleMessage_EquipItemMessage` 0x006BE330) by the base item's `Type`
/// and its `SoundVariation` (bitm_base column 0xEC2488DC, `CCItem::GetSoundVariation` 0x00753170).
pub fn equip_sound_row(item_type: i32, variation: i32) -> i32 {
    match item_type {
        2 => 0x13 + 2 * i32::from(variation != 0),
        3 => 0x17,
        4 => 0x17 + 2 * i32::from(variation == 0),
        5 => 0x15,
        6 => 0x1B,
        8 => 0x4E,
        _ => 0xE,
    }
}

/// The row of an unequip (`HandleMessage_UnequipItemMessage` 0x006BC050): the equip table one row on.
pub fn unequip_sound_row(item_type: i32, variation: i32) -> i32 {
    match item_type {
        2 => 0x14 + 2 * i32::from(variation != 0),
        3 => 0x18,
        4 => 0x18 + 2 * i32::from(variation == 0),
        5 => 0x16,
        6 => 0x1C,
        8 => 0x4F,
        _ => 0x11,
    }
}

/// The base item's `Type` and `SoundVariation`, which choose an equip's and an unequip's sound row. The messages ask them
/// of the item they found (0x006BE330, 0x006BC050); no item is a type and a variation of 0, the rows' fallback.
fn sound_cells(world: &World, tables: &dyn Data, item: u32) -> (i32, i32) {
    let Some(item) = crate::game::items::inventory::item(world, item) else {
        return (0, 0);
    };
    (
        bitm_base::type_(tables, item.base_item),
        bitm_base::sound_variation(tables, item.base_item),
    )
}

/// The equip screen's `GUI.SelectedChar.EquipItem <item> <slot>` (255: the item's own slot), `EquipItemMessage`
/// (0x006BE330): the item, from wherever it is held, equipped on the creature in its active weapon set
/// (`CCCreature::Equip`) with the equip-by-player bit (0x80) set in the global item flags for the call, so the EQUIP
/// event tells the scripts the player did it. The click plays only where the equip was done. An item that is not found
/// is neither equipped nor sounded.
pub fn equip_item_gui(game: &mut Game<'_>, creature: u32, item: u32, slot: i32) -> GuiItemMove {
    if game.world.get(item).is_none() {
        return GuiItemMove::default();
    }
    let (kind, variation) = sound_cells(game.world, game.tables(), item);
    let done = crate::game::items::inventory::with_flags(game, EQUIP_EVENT_FLAG, |game| {
        crate::game::items::equipment::equip(game, creature, item, slot, -1)
    });
    GuiItemMove {
        done,
        sound_row: done.then(|| equip_sound_row(kind, variation)),
        flash_full: false,
    }
}

/// `GUI.SelectedChar.UnequipItem <item>` (`UnequipItemMessage`, 0x006BC050): the click plays first, whatever comes of the
/// unequip; an unequip the backpack refused flashes the inventory's full overlay (`Inventory.FlashFullOverlay`). An id
/// that is not an item's (`GetItemById` 0x005D5870: an object of type 7 alone) is neither unequipped nor sounded.
pub fn unequip_item_gui(game: &mut Game<'_>, creature: u32, item: u32) -> GuiItemMove {
    if game
        .world
        .get(item)
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Item)
    {
        return GuiItemMove::default();
    }
    let (kind, variation) = sound_cells(game.world, game.tables(), item);
    let done = crate::game::items::equipment::unequip(game, creature, item);
    GuiItemMove {
        done,
        sound_row: Some(unequip_sound_row(kind, variation)),
        flash_full: !done,
    }
}

/// `CCItem::HandleMessage_RepairItemMessage` (0x00752CD0): the item is no longer damaged (its attribute +0x5E0, the field saved
/// as Damaged, set 0 through the attribute's vtable +0x54) and the interface plays row 0x4D, "Click". The message is
/// `GUI::RepairItemMessage`, whose `Create` 0x00607BD0 has no caller but the by-name registration (0x006130EF, from
/// `DragonAgeGUISystem` 0x00613B40): nothing in the exe's code posts it, so the shipped game never sends it. The handler is
/// ported for the by-name path alone (ledger: left).
pub fn repair_item_gui(world: &mut World, item: u32) -> GuiItemMove {
    let Some(data) = world.item_mut(item) else {
        return GuiItemMove::default();
    };
    data.damaged = false;
    GuiItemMove {
        done: true,
        sound_row: Some(REPAIR_SOUND_ROW),
        flash_full: false,
    }
}

/// The `sound_gui` row of a repair (`RepairItemMessage`'s handler, 0x00752CD0).
pub const REPAIR_SOUND_ROW: i32 = 0x4D;

/// `CCCreature::Equip` for a script or a caller with no interface in it: [`equip_item_gui`] without the player bit.
pub fn equip_item(game: &mut Game<'_>, creature: u32, item: u32, slot: i32) -> bool {
    crate::game::items::equipment::equip(game, creature, item, slot, -1)
}

/// `CCCreature::Unequip` (0x006B7690): the item into the creature's backpack.
pub fn unequip_item(game: &mut Game<'_>, creature: u32, item: u32) -> bool {
    crate::game::items::equipment::unequip(game, creature, item)
}

/// The inventory's close (`GUIInventory::Close` 0x007315E0, 0x007317B9-0x0073189E): for each active party member whose
/// active set's main hand is empty and whose off hand holds anything but a shield (bitm_base `Type` 3, `TYPE_SHIELD`),
/// that item is unequipped (`CCCreature::Unequip` 0x006B7690) and equipped in the main hand of the active set
/// (`CCCreature::Equip(item, 0, -1)` 0x006BC7F0), so its UNEQUIP and EQUIP reach the scripts. The unequip's result is not
/// looked at (0x00731872), and the equip is the plain one (its flags 0x52, 0x006BC83B, not the wrappers' bypass 0x100): a
/// main hand that does not take the item leaves it in the backpack.
pub fn move_lone_off_hands(game: &mut Game<'_>) {
    for member in crate::game::party::membership::members(game.world) {
        let set = active_set(game.world, member);
        let (main, off) = (
            in_slot(game.world, member, SLOT_MAIN, set),
            in_slot(game.world, member, SLOT_OFFHAND, set),
        );
        // The off hand's item's own `GetBaseItemType`, the item already in hand.
        if let (None, Some(item)) = (main, off)
            && game.world.item(item).is_none_or(|i| {
                bitm_base::type_(game.tables(), i.base_item) != crate::game::items::equipment::TYPE_SHIELD
            })
        {
            crate::game::items::equipment::unequip(game, member, item);
            crate::game::items::equipment::equip(game, member, item, SLOT_MAIN, -1);
        }
    }
}

/// Ammunition made again for a creature's weapon sets where a load restored its equipment (made ammunition is never
/// saved): the ammunition step of every add to the equipment (`Equipment::OnItemAdded` 0x00797D10), for each set's items.
pub fn make_ammo(game: &mut Game<'_>, creature: u32) {
    for set in 0..2 {
        crate::game::items::equipment::default_ammo(game, creature, set);
    }
}

/// A weapon shot's Projectile Fire: the shooter's real ammunition spent one, ammunition made where the slot is empty.
pub fn shot_fired(game: &mut Game<'_>, creature: u32) {
    crate::game::items::equipment::shot_fired(game, creature);
}

/// `GUI.SelectedChar.DropItem <item>`: the item out of whoever holds it and destroyed (the panel's destroy;
/// `CCCreature::HandleMessage_DropItemMessage` 0x006A72E0): `ForScript_RemoveItem(item, -1)` with the global flag 0x400 set, so
/// its INVENTORY_REMOVED and UNEQUIP are delivered at once. The store's sale and purchase destroy an item the same way.
pub fn destroy_item(game: &mut Game<'_>, item: u32) {
    crate::game::items::inventory::with_flags(game, DELIVER_NOW, |game| {
        crate::game::items::inventory::remove_and_destroy(game, item)
    });
}

/// `CCCreature::HandleMessage_DropItemMessage` (0x006A72E0) on the creature the screen shows: the item destroyed
/// ([`destroy_item`]), then the creature's quickbar step (`UpdateQuickbarUsable` 0x0071D4A0).
///
/// An id that is no item (`GetItemById` answering 0, 0x006A732A) is neither destroyed nor answered done. The removal itself
/// cannot refuse for an item that exists: `CanRemoveChecked` passes any non-null item (`ItemLocation::CanRemove`
/// answers `item != 0`), and `ForScript_RemoveItem` (0x00762100) answers success for one with no holder.
pub fn drop_item_gui(game: &mut Game<'_>, creature: u32, item: u32) -> GuiItemMove {
    if crate::game::items::inventory::item(game.world, item).is_none() {
        return GuiItemMove::default();
    }
    destroy_item(game, item);
    through_functions(game, |f| crate::gui::quickbar::update_quickbar_usable(f, creature));
    GuiItemMove {
        done: true,
        ..Default::default()
    }
}

impl World {
    /// An item's own values (`CCItem`'s), the part of the object of id `id`: none for an id naming no object and for an
    /// object of another kind.
    pub fn item(&self, id: u32) -> Option<&crate::game::items::ItemData> {
        self.part(id)
    }

    /// [`World::item`], to change it: the part is marked changed, not the object.
    pub fn item_mut(&mut self, id: u32) -> Option<&mut crate::game::items::ItemData> {
        self.part_mut(id)
    }
}

#[cfg(test)]
// An item's contracts as the scripts see them: its area (`CCItem::GetArea` 0x00753030); equipping and unequipping
// (`CCCreature::Equip` 0x006BC7F0, `CCCreature::Unequip` 0x006B7690), the ammunition they make and destroy
// (`MakeAmmunition` 0x006A0750, `DestroyMadeAmmo` 0x006A5CD0), the items a template makes
// (`CCItem::CreateItemsFromTemplate` 0x007595A0), the training events they send (`TutorialControl::SendEvent`
// 0x00693290), the quickbar's usable marks (`CCCreatureStats::UpdateQuickbarUsable` 0x0071D4A0) and the projectiles a
// changed appearance lets go (`CCCreature::SetAppearance` 0x006C1400).
mod items_tests {

    use crate::math::Vec3;
    use crate::scripting::value::Value::{Int as I, Object as O, String as S};
    use crate::test_support::{call, creature, world};
    use std::collections::HashMap;
    use std::sync::Arc;

    use crate::scripting::commands::names::{
        EQUIP_ITEM, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_TARGET, GET_EVENT_TYPE,
        SET_LOCAL_INT, SET_LOCAL_OBJECT, SET_QUICKSLOT_BAR,
    };

    use crate::game::items::ItemData;
    use crate::game::items::ItemTemplate;
    use crate::gui::quickbar::QuickSlot;
    use crate::scripting::commands::Functions;
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;

    /// An item held by `holder` (its location's owner), its own area left at `stale`.
    fn held_item(w: &mut World, holder: u32, stale: u32) -> u32 {
        let item = w.add(ObjectType::Item, "i", "i", stale, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: 1,
            stack: 1,
            ..Default::default()
        });
        data.owner = holder;
        w.insert_part(item, data);
        item
    }

    /// GetArea (223, `ScriptCommand::GetAreaOrAttackTarget` 0x00655000) reads the object's own area dword (`MOV ESI, [EAX+0x254]`,
    /// 0x00655048) and makes no call to the holder: a held item answers the area it holds, whatever its holder's, and an item
    /// with no holder or one in the party's pool answers its own too.
    #[test]
    fn get_area_0x00655000_reads_a_held_items_own_area() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let holder = creature(&mut w, area, 0, Vec3::ZERO);
        let item = held_item(&mut w, holder, area);
        w.put_in_area(holder, other);
        assert_eq!(call(&mut w, holder, 223, &[O(item)]), [O(area)]);
        let party = w.party();
        let pooled = held_item(&mut w, party, area);
        assert_eq!(call(&mut w, holder, 223, &[O(pooled)]), [O(area)]);
        let loose = held_item(&mut w, OBJECT_INVALID, area);
        assert_eq!(call(&mut w, holder, 223, &[O(loose)]), [O(area)]);
        assert_eq!(
            call(&mut w, holder, 223, &[O(area)]),
            [O(OBJECT_INVALID)],
            "an area is no object"
        );
    }

    /// bitm_base (table 6) as the game's rows have it, cut down: a shortbow (19) shooting arrows (27), crossbow bolts (28), a
    /// longsword (2); the templates by resref; and the abilities' AbilityType (table 1).
    #[derive(Default)]
    struct Rows {
        ints: HashMap<(i32, &'static str, i32), i32>,
        strings: HashMap<(i32, &'static str, i32), String>,
        templates: HashMap<String, ItemTemplate>,
    }

    const BOW: i32 = 19;

    const ARROWS: i32 = 27;

    const BOLTS: i32 = 28;

    const SWORD: i32 = 2;

    const SHIELD: i32 = 6;

    const STAFF: i32 = 9;

    const STAFF_BOLT: i32 = 101;

    /// An item ability (abi_base AbilityType 4).
    const POTION_ABILITY: i32 = 500;

    impl Rows {
        fn new() -> Self {
            let mut r = Rows::default();
            // (base item, Type, EquippableSlots, StackSize, Ammo)
            for (base, kind, slots, stack, ammo) in [
                (BOW, 6, 1, 1, ARROWS),
                (ARROWS, 7, 4, 99, 0),
                (BOLTS, 7, 4, 99, 0),
                (SWORD, 2, 3, 1, 0),
                (SHIELD, 3, 2, 1, 0),
                (STAFF, 5, 3, 1, STAFF_BOLT),
                (STAFF_BOLT, 7, 4, 1, 0),
            ] {
                r.ints.insert((6, "Type", base), kind);
                r.ints.insert((6, "EquippableSlots", base), slots);
                r.ints.insert((6, "StackSize", base), stack);
                r.ints.insert((6, "Ammo", base), ammo);
            }
            // The bolt is spent by a shot (`Projectile`, column 0x15032bb).
            r.ints.insert((6, "Projectile", STAFF_BOLT), 1);
            r.ints.insert((1, "AbilityType", POTION_ABILITY), 4);
            r
        }
    }

    impl Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            self.ints
                .iter()
                .find(|((t, c, r), _)| *t == table && c.eq_ignore_ascii_case(column) && *r == row)
                .map(|(_, v)| *v)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            self.strings
                .iter()
                .find(|((t, c, r), _)| *t == table && c.eq_ignore_ascii_case(column) && *r == row)
                .map(|(_, v)| v.clone())
        }
        fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
            self.templates.get(resref).cloned()
        }
    }

    /// Scripts by name.
    #[derive(Default)]
    struct Table(HashMap<String, Arc<Script>>);

    impl Table {
        fn with(mut self, name: &str, mut ops: Vec<Op>) -> Self {
            ops.push(Op::Retn);
            self.0.insert(name.into(), Arc::new(Script::assemble(name, ops)));
            self
        }
    }

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    fn text(t: &str) -> Value {
        S(Arc::from(t))
    }

    /// `SetLocalInt(on, name, GetEventType(GetCurrentEvent()))` (64, 111, 108).
    fn keep_kind(on: u32, name: &str) -> Vec<Op> {
        vec![
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Const(text(name)),
            Op::Const(O(on)),
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
        ]
    }

    /// The tutorial script: on the module, the event's type, its int 0, its target and its creator (64, 73, 108, 109, 111, 113,
    /// 126), and its OBJECT_SELF's mark (a local int set on the event's target).
    fn genev_tutorial(module: u32) -> Vec<Op> {
        let mut ops = keep_kind(module, "kind");
        ops.extend([
            Op::Const(I(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
            Op::Const(text("int0")),
            Op::Const(O(module)),
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TARGET,
                args: 1,
            },
            Op::Const(text("target")),
            Op::Const(O(module)),
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_CREATOR,
                args: 1,
            },
            Op::Const(text("creator")),
            Op::Const(O(module)),
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
        ]);
        ops
    }

    /// A world with its tables and scripts, run as a script runs a command.
    struct Rig {
        w: World,
        area: u32,
        rows: Rows,
        scripts: Table,
    }

    impl Rig {
        fn new() -> Self {
            let (mut w, area) = world();
            let module = w.module();
            // What genev_tutorial keeps, declared as the campaign declares the module's variables.
            crate::test_support::declare_ints(&mut w, module, &["kind", "int0"]);
            crate::test_support::declare_objects(&mut w, module, &["target", "creator"]);
            Rig {
                w,
                area,
                rows: Rows::new(),
                scripts: Table::default().with("genev_tutorial", genev_tutorial(module)),
            }
        }

        fn with<T>(&mut self, call: impl FnOnce(&mut Functions<'_>) -> T) -> T {
            let mut f = crate::scripting::delivery::functions(&mut self.w);
            f.game.tables = Some(&self.rows);
            f.game.scripts = Some(&mut self.scripts);
            call(&mut f)
        }

        /// A script command run by `caller` with `args`, the tables and scripts at hand: what it leaves on the stack.
        fn call(&mut self, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = caller;
            self.with(|f| machine.run(&script, f).unwrap());
            machine.stack().to_vec()
        }

        /// An item of `base` with no holder.
        fn item(&mut self, base: i32) -> u32 {
            let item = self.w.add(ObjectType::Item, "i", "i", self.area, Vec3::ZERO);
            let data = ItemData::of(&ItemTemplate {
                base_item: base,
                stack: 1,
                ability: -1,
                ..Default::default()
            });
            self.w.insert_part(item, data);
            item
        }

        /// EquipItem (392) into `slot` of the active set: its answer.
        fn equip(&mut self, creature: u32, item: u32, slot: i32) -> bool {
            self.call(creature, EQUIP_ITEM, &[O(creature), O(item), I(slot), I(-1)]) == [I(1)]
        }

        /// The hero, the controlled creature, in a training mode whose step waits for `kind` (and the one event `event`).
        fn training(&mut self, kind: i32, event: Option<u64>) -> u32 {
            let hero = self.w.hero();
            crate::game::party::selection::set_selection(&mut self.w, hero, false);
            self.w.interface_mut().training_mode = 2;
            self.w.interface_mut().tutorials.waiting = Some(crate::gui::tutorials::Waiting { step: 1, kind, event });
            hero
        }

        /// The module's int `name` as genev_tutorial kept it: none where it holds the declared 0, as no event's type is.
        fn module_int(&self, name: &str) -> Option<i32> {
            self.w
                .script_state(self.w.module())
                .unwrap()
                .locals
                .ints
                .get(name)
                .copied()
                .filter(|v| *v != 0)
        }

        fn module_object(&self, name: &str) -> Option<u32> {
            self.w
                .script_state(self.w.module())
                .unwrap()
                .locals
                .objects
                .get(name)
                .copied()
        }
    }

    /// `UserTogglePauseMessage` (0x006403C0) in a paused training mode whose step waits for 1069: the toggle asks for the
    /// unpause (0x006403D6 SETZ) with byPlayer 1 (0x006403C7), so SetPaused sends the step its event (0x005D67CF), which
    /// genev_tutorial hears before the call returns, and the game goes on.
    #[test]
    fn user_toggle_pause_0x006403c0_sends_the_waiting_step_its_unpause_event() {
        let mut r = Rig::new();
        r.training(crate::world::TRAINING_UNPAUSE, None);
        r.w.set_paused(true);
        let pause = !r.w.paused();
        assert!(r.with(|f| f.user_set_paused(pause)));
        assert!(!r.w.paused());
        assert_eq!(r.module_int("kind"), Some(crate::world::TRAINING_UNPAUSE));
    }

    /// `TutorialControl::SendEvent` (0x00693290), from the player's unpause (`SetPaused` 0x005D67CF): past its gates it asks for
    /// the controlled creature and, there being one (0x006932F8), runs genev_tutorial on it at once, before the call returns:
    /// the script's event targets the creature (DeliverEventScript gives an untargeted event its object) and has no creator
    /// (`CScriptEvent::CScriptEvent` 0x0069BAC0), its int 0 the training mode. Nothing is left queued. With no controlled
    /// creature nothing is sent, and the unpause still goes on (0x005D67CF goes on to the unpause whatever SendEvent did). The gates: the
    /// player's unpause passes no event (0x006932BE); no training mode (0x006932D3) or another awaited type (0x006932E3) sends
    /// nothing.
    #[test]
    fn send_event_0x00693290_runs_genev_tutorial_on_the_controlled_creature_at_once() {
        let mut r = Rig::new();
        let hero = r.training(1069, None);
        r.w.set_paused(true);
        let queued = r.w.queue_len();
        assert!(r.with(|f| f.user_set_paused(false)));
        assert!(!r.w.paused());
        assert_eq!(r.module_int("kind"), Some(1069));
        assert_eq!(r.module_int("int0"), Some(2), "the mode is the event's int 0");
        assert_eq!(r.module_object("target"), Some(hero));
        assert_eq!(r.module_object("creator"), Some(OBJECT_INVALID));
        assert_eq!(r.w.queue_len(), queued, "delivered inside the call, not queued");

        let mut r = Rig::new();
        r.training(1069, None);
        r.w.party_state_mut().selection.put(&[]);
        r.w.set_paused(true);
        assert!(r.with(|f| f.user_set_paused(false)));
        assert_eq!(
            r.module_int("kind"),
            None,
            "no controlled creature: nothing sent (0x006932F8)"
        );

        // No training mode: the unpause is not the training's, and nothing is sent.
        let mut r = Rig::new();
        r.training(1069, None);
        r.w.interface_mut().training_mode = 0;
        r.w.set_paused(true);
        assert!(r.with(|f| f.user_set_paused(false)));
        assert_eq!(r.module_int("kind"), None);
        // A step awaiting another type hears nothing of an equip.
        let mut r = Rig::new();
        let hero = r.training(1070, None);
        let sword = r.item(SWORD);
        assert!(r.equip(hero, sword, 0));
        assert_eq!(r.module_int("kind"), None);
    }

    /// `CCCreatureStats::UpdateQuickbarUsable` (0x0071D4A0) is a round-robin: each call asks `CanUseAbility` of the one slot at
    /// the cursor and moves the cursor on (0x0071D53E), and only the call that ends the cycle publishes the reasons to the
    /// ability instances (`PublishQuickslotReasons` 0x0071D2B0, `SetInstanceError` 0x0062AFD0). So an item slot whose item is
    /// gone shows its reason only once every slot of the bar has been asked. A creature neither controlled (0x0071D4F3) nor
    /// selected (0x0071D4F7: none selected; 0x0071D50F: another) is not refreshed, the selected one is; a creature with no bars
    /// (0x0071D4B4) is left alone.
    #[test]
    fn update_quickbar_usable_0x0071d4a0_publishes_once_a_cycle() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        crate::game::party::selection::set_selection(&mut r.w, hero, false);
        let mut bar = crate::gui::quickbar::Quickbar::default();
        for n in 0..3 {
            let mut slot = QuickSlot::ability(POTION_ABILITY);
            slot.tag = format!("potion{n}");
            slot.template = format!("potion{n}_resref");
            bar.slots.insert((0, n), slot);
        }
        r.w.interface_mut().quickbars.insert(hero, bar);
        // The bar is rebuilt each frame by the creature's update (`RefreshIsInParty` 0x006BD4D0): its item instances exist.
        r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, hero));
        let errors = |w: &World| -> Vec<i32> {
            let bar = &w.interface().quickbars[&hero];
            (0..3)
                .map(|n| bar.error(POTION_ABILITY, &format!("potion{n}")))
                .collect()
        };
        for _ in 0..2 {
            r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, hero));
            assert_eq!(errors(&r.w), [-1, -1, -1], "nothing shown before the cycle ends");
        }
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, hero));
        assert_eq!(errors(&r.w), [crate::game::abilities::gate::REASON_NO_ITEM; 3]);

        // Another creature's bar, neither controlled nor selected, is left as it is.
        let other = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let mut bar = crate::gui::quickbar::Quickbar::default();
        bar.slots.insert((0, 0), QuickSlot::ability(POTION_ABILITY));
        r.w.interface_mut().quickbars.insert(other, bar);
        r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, other));
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, other));
        assert_eq!(r.w.interface().quickbars[&other].error(POTION_ABILITY, ""), -1);
        r.w.interface_mut().selected_char = Some(hero);
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, other));
        assert_eq!(
            r.w.interface().quickbars[&other].error(POTION_ABILITY, ""),
            -1,
            "another is selected"
        );
        // Selected, its one-slot bar is a cycle of one.
        r.w.interface_mut().selected_char = Some(other);
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, other));
        assert_eq!(
            r.w.interface().quickbars[&other].error(POTION_ABILITY, ""),
            crate::game::abilities::gate::REASON_NO_ITEM
        );
        // No bars: nothing to refresh, nothing made.
        let bare = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        r.w.interface_mut().selected_char = Some(bare);
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, bare));
        assert!(!r.w.interface().quickbars.contains_key(&bare));
    }

    /// `AbilityChains::RebuildMovieQuickSlots` (0x0062E680) makes the instance of an item slot's ability only while the party
    /// data is dirty (0x0062E688, cleared at 0x0062E7B0) and only for a slot whose resref (+0x20) is not empty
    /// (`CResRef::IsNotEmpty` 0x0062E750, the test before `CreateAbilityInstance` 0x0062E763). `PublishQuickslotReasons`
    /// (0x0071D2B0) reaches an instance through `SetInstanceError` (0x0062AFD0), which sets nothing where `FindInstance` finds
    /// none: so a slot of an item with no template shows no reason, and a slot given its template after the rebuild has none
    /// until `SetQuickslotBar` (0x00719B07) or `SetQuickslot` (0x0071F47C) marks the bar dirty again.
    #[test]
    fn rebuild_movie_quick_slots_0x0062e680_makes_an_item_instance_only_for_a_slot_with_a_resref_while_dirty() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        crate::game::party::selection::set_selection(&mut r.w, hero, false);
        let mut bar = crate::gui::quickbar::Quickbar::default();
        for n in 0..2 {
            let mut slot = QuickSlot::ability(POTION_ABILITY);
            slot.tag = format!("potion{n}");
            bar.slots.insert((0, n), slot);
        }
        bar.slots.get_mut(&(0, 1)).unwrap().template = "potion1_resref".into();
        r.w.interface_mut().quickbars.insert(hero, bar);
        let cycle = |r: &mut Rig| {
            r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, hero));
            for _ in 0..2 {
                r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, hero));
            }
            let bar = &r.w.interface().quickbars[&hero];
            [
                bar.error(POTION_ABILITY, "potion0"),
                bar.error(POTION_ABILITY, "potion1"),
            ]
        };
        assert_eq!(
            cycle(&mut r),
            [-1, crate::game::abilities::gate::REASON_NO_ITEM],
            "only the slot with a resref has an instance to show its reason"
        );
        // The first slot is given its resref, but the bar is not dirty: nothing is rebuilt.
        r.w.interface_mut()
            .quickbars
            .get_mut(&hero)
            .unwrap()
            .slots
            .get_mut(&(0, 0))
            .unwrap()
            .template = "potion0_resref".into();
        assert_eq!(cycle(&mut r)[0], -1, "a clean bar is not rebuilt");
        // SetQuickslotBar (328) marks it dirty, and the rebuild makes the instance.
        r.call(hero, SET_QUICKSLOT_BAR, &[O(hero), I(1)]);
        r.call(hero, SET_QUICKSLOT_BAR, &[O(hero), I(0)]);
        assert_eq!(cycle(&mut r)[0], crate::game::abilities::gate::REASON_NO_ITEM);
    }

    /// `CAppearance::SlotOfInventorySlot` (0x007480D0), `Items::MaskToSlot` (0x00A66490), `SetSlotFromItem` (0x00748DA0) and
    /// `ClearInventorySlot` (0x007489C0): the appearance slot an item's looks go in, and what equip and unequip write there (the
    /// heraldry list a save keeps, GFF4 0x3FC6).
    #[test]
    fn slot_of_inventory_slot_and_mask_to_slot_pick_the_appearance_slot_that_equip_and_unequip_write() {
        use crate::animation::character::{
            NO_BASE_ITEM, NO_SLOT, NO_VARIATION, SlotLooks, mask_to_slot, slot_of_inventory_slot,
        };
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 6, 7, 8].map(slot_of_inventory_slot),
            [3, 4, 4, NO_SLOT, 0, 5, 2, 1, 6]
        );
        // The lowest set bit of the mask, none past bit 19 or for an empty mask.
        assert_eq!(
            [0b1010, 0, 1 << 19, 1 << 20].map(mask_to_slot),
            [1, NO_SLOT, 19, NO_SLOT]
        );
        let mut looks = SlotLooks::default();
        /// Fixture: a chest item's base item and variation.
        const BASE_ITEM: u16 = 123;
        /// Fixture: a chest item's variation.
        const VARIATION: u8 = 4;
        /// Fixture: the chest's inventory slot.
        const CHEST: i32 = 4;
        /// Fixture: a heraldry byte.
        const HERALDRY: u8 = 9;
        /// Fixture: a material.
        const MATERIAL: i32 = 33;
        looks.set_slot_from_item(CHEST, BASE_ITEM, VARIATION, HERALDRY, MATERIAL);
        assert_eq!((looks.heraldry[0], looks.material[0]), (Some(HERALDRY), MATERIAL));
        // The base item and variation are kept too (0x00748DA0: SetSlotBaseItem, SetSlotVariation), read by 0x00747CF0, 0x00747D30.
        assert_eq!(
            (looks.get_slot_base_item(0), looks.get_slot_variation(0)),
            (BASE_ITEM, VARIATION)
        );
        // An inventory slot with no appearance slot writes nothing.
        /// Fixture: an inventory slot with no appearance slot.
        const NO_APPEARANCE_SLOT: i32 = 3;
        looks.set_slot_from_item(NO_APPEARANCE_SLOT, BASE_ITEM, VARIATION, HERALDRY, MATERIAL);
        assert_eq!(looks.heraldry.iter().flatten().count(), 1);
        looks.clear_inventory_slot(CHEST);
        assert_eq!((looks.heraldry[0], looks.material[0]), (Some(0xFF), -1));
        assert_eq!(
            (looks.get_slot_base_item(0), looks.get_slot_variation(0)),
            (NO_BASE_ITEM, NO_VARIATION)
        );
        // A slot nothing has written holds the constructor's -1 and a slot of 7 or more answers 0xFF (0x00747DC5).
        let fresh = SlotLooks::default();
        assert_eq!(fresh.get_slot_material_type(3), -1);
        assert_eq!(fresh.get_slot_material_type(7), 0xFF);
        assert_eq!(fresh.get_slot_material_type(NO_SLOT), 0xFF);
        // A slot of 7 or more is not kept (0x00747D90, 0x00747DD0).
        looks.set_slot_heraldry(7, 1);
        looks.set_slot_material_type(NO_SLOT, 1);
        assert_eq!(looks.heraldry.iter().flatten().count(), 1);
    }
}
