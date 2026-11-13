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
//! call at 0x0075473A), which `ItemView` has no field for. Whether the inventory movie reads them is the movie's (INFERRED: 0x0075473A, it
//! does not, observed by Eluvian's `gui` tool on the item's data tree). `ListItemLocation::ReAddItem` 0x007CA770 (a backpack's slot) takes an item out and
//! adds it again with the inventory flags 0x46 (no events, no alert, no new mark): `set_material` does it (SetItemMaterialType 0x00756540).
//!
//! An item's own properties (the `.uti`'s PropertiesList, AddItemProperty) are item_props.rs's. An item's heraldry is
//! kept (SetItemHeraldry); the model it repaints is the host's.

pub mod can_use;
pub(crate) mod equipment;
pub(crate) mod functions;
mod inventory;
pub(crate) mod item_props;
pub(crate) mod loot;
pub mod runes;
pub(crate) mod saved;

#[cfg(test)]
mod tests;

use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;
use crate::world::game::Data;
use crate::world::properties::MODIFIER;
use crate::world::{Locals, World};

/// `CItem::GetInventorySize` (0x00A66570): the item's base item row's InvSlotWidth (0xABC4B477) and InvSlotHeight (0xDC0F6A8A) in
/// bitm_base (table 6), each -1 where the row or the column is missing (both start at -1, 0x00A66579).
pub fn get_inventory_size(data: &dyn Data, base_item: i32) -> [i32; 2] {
    /// 0x00A66579: the value a missing row or column leaves.
    const MISSING: i32 = -1;
    ["InvSlotWidth", "InvSlotHeight"].map(|column| data.m2da_int(BITM_BASE, column, base_item, "").unwrap_or(MISSING))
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

/// The m2da tables items read: bitm_base, materialtypes, itemstatdefines, itemstats,
/// materialrules, itemprps (DAOLib dev/gda_tables.csv).
pub(crate) const BITM_BASE: i32 = 6;
const MATERIAL_TYPES: i32 = 89;
const ITEM_STAT_DEFINES: i32 = 109;
const ITEM_STATS: i32 = 110;
const MATERIAL_RULES: i32 = 159;
const ITEM_PROPERTIES: i32 = 107;
/// TS_Material: the materials of each material progression, by level (`ScaleEquippedItems`).
const TS_MATERIAL: i32 = 199;
/// apr_base, the appearances.
const TABLE_APPEARANCE: i32 = 2;
/// areadata, the areas by their AREA_ID.
const TABLE_AREA_DATA: i32 = 225;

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
    let Some(i) = world.get(item).and_then(|o| o.item.as_ref()) else {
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
        if let Some(i) = world.get_mut(id).and_then(|o| o.item.as_mut())
            && (id == item || (InventoryList::of(i) == own_list && i.props.stacking_group == group))
        {
            i.newly_acquired = false;
        }
    }
}

/// script.ldf's `EVENT_TYPE_*` of items.
pub(crate) const EVENT_INVENTORY_ADDED: i32 = 6;
pub(crate) const EVENT_INVENTORY_REMOVED: i32 = 7;
const EVENT_EQUIP: i32 = 11;
pub(crate) const EVENT_UNEQUIP: i32 = 12;

/// The bits of the engine's global item flags (0x00C371B4) the item code reads (DAOLib dev/ITEMS.md, "Taking loot"):
/// no inventory events, no "Items received" alert, `Backpack::CanAdd` skipped, the `CanAdd` and `CanRemove` wrappers
/// skipped, and the events delivered at once.
pub(crate) const NO_EVENTS: u32 = 0x2;
/// Bit 0 of the global item flags: `ItemLocation::Add` (0x00762240, the test at 0x0076231D on the flags' low byte) skips both
/// merges, the occupant's and the iterator's, and places the item as its own entry.
pub(crate) const NO_MERGE: u32 = 0x1;
pub(crate) const NO_ALERT: u32 = 0x4;
pub(crate) const NO_CAN_ADD: u32 = 0x10;
/// Bit 3 of the global item flags, which `ItemLocation::AddItemTo` (0x00762B90) sets around its add (`g_inventoryFlags | 8`); no rule
/// ported reads it.
pub(crate) const ADD_ITEM_TO: u32 = 0x8;

/// `ItemLocation::AddItemTo` (0x00762B90): the item placed in `to`'s inventory with the global item flags |= 8 around the add
/// ([`ADD_ITEM_TO`], read by no rule ported), so an item that can stack merges onto what is there. No `can_add` test of its own: the
/// caller's flags say (0x10 skips it); what does not fit is placed. The store's close (0x007EC8B0) adds each item it took out so, under
/// the flags 0x10 (its calls at 0x007ECD6D and 0x007ECE33).
pub(crate) fn add_item_to(f: &mut crate::vm::functions::Functions<'_>, item: u32, to: u32) -> bool {
    f.with_flags(ADD_ITEM_TO, |f| f.add_item(item, to))
}
pub(crate) const NO_WRAPPER_CHECK: u32 = 0x100;
/// The party's OnItemAdded does not mark the item newly acquired.
pub(crate) const NO_NEW_MARK: u32 = 0x40;
pub(crate) const DELIVER_NOW: u32 = 0x400;
/// No ammunition is made (`MakeAmmunition` 0x006A0750 returns at once, test at 0x006A0780); the weapon-set switch sets
/// 0x202 (DAOLib dev/ITEMS.md).
pub(crate) const NO_AMMO: u32 = 0x200;

/// Bit 7 of the global inventory flags, which `CCCreature::OnItemEquipped` (0x006C16E0) hands the EQUIP and UNEQUIP events as
/// their int 1. Nothing read sets it, so it is 0 unless a host does.
pub(crate) const EQUIP_EVENT_FLAG: u32 = 0x80;

/// script.ldf's `GET_ITEMS_OPTION_*`.
const OPTION_BACKPACK: i32 = 0;
const OPTION_EQUIPPED: i32 = 2;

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
    /// (`ItemData::of`). INFERRED: the labels, which are data (0x00B1C840, 0x00B1C834) and not in the load's code; they are
    /// the two ints of the `.uti` schema (DAOLib `Gff3Schema.cpp`, in every item template of the install) the load reads
    /// by no other label, and their lengths fit the exe's string table between `PropertiesList` (0x00B1C824, 16 bytes
    /// before 0x00B1C834) and `CraftingRecipeID` (0x00B1C850): 12 bytes for `OnHitPower`, 16 for `OnHitEffectID`.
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
#[derive(Clone, Debug, PartialEq)]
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
    /// Its trade state (item +0x5C0, `StoreFlag`): 0 none, 1 bought from a store, 2 sold to one. Kept on the item, not
    /// per store, and not saved (the item writer has no field for it).
    pub trade: i32,
    /// Its Cost (+0x5A8, per unit): counted by `recalculate_cost` (0x00755430) from `base_cost`, the material, the
    /// properties and the runes, and kept as it is by a save's load.
    pub value: i32,
    /// The Cost of its template (+0x5B8, `BaseCost` in a save): what `value` is counted from.
    pub base_cost: i32,
    /// The template's InvSubgroup (+0x5BC), which the lists' sort by type reads; copied with the item (`CopyFrom`
    /// 0x007589D0), not saved.
    pub sub_group: i32,
    pub ability: i32,
    /// What its stats added to its wearer's property modifiers while equipped: (property,
    /// amount), taken off as they were put on.
    pub applied: Vec<(i32, f32)>,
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
            current: crate::effects::NO_PROPERTY_VFX,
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
    /// writes it, `InsertItem` 0x007CAC30 sets it back): kept as a save has it, 0 for an item made in play. What assigns
    /// it in play is not found (DAOLib dev/SAVES.md).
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
            trade: 0,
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
            applied: Vec::new(),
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
/// to its holder), and only then does `CCObject::EventHandler` (0x00698A50) destroy it (`World::destroy_due`). The caller has
/// made the destroyable test.
pub(crate) fn remove_before_destroy(world: &mut World, item: u32) {
    if world
        .get(item)
        .is_some_and(|o| o.kind == crate::world::ObjectType::Item)
    {
        crate::vm::functions::Functions::new(world).take_item(item);
    }
}

/// An item destroyed leaves whoever held it: out of its slot or inventory, what its stats added
/// to the wearer's modifiers taken off (World::destroy, which has no scripts to tell).
pub(crate) fn release(world: &mut World, id: u32, tag: &str, item: &ItemData) {
    let Some(owner) = world.get_mut(item.owner) else {
        return;
    };
    owner.equipped.retain(|_, i| *i != id);
    owner.weapon_sets.retain(|_, i| *i != id);
    let was_packed = owner.inventory.contains(&id);
    owner.inventory.retain(|i| *i != id);
    if was_packed && item.owner == world.party() {
        crate::party::item_abilities::remove_item_ability_from_members(world, id, item.ability, tag);
    }
    let Some(owner) = world.get_mut(item.owner) else {
        return;
    };
    for (p, v) in &item.applied {
        *owner.properties.entry((*p, MODIFIER)).or_insert(0.0) -= v;
    }
}

/// A creature's active weapon set (`SwitchWeaponSet`'s, combat.rs), 0 until switched.
fn active_set(world: &World, creature: u32) -> i32 {
    world
        .get(creature)
        .and_then(|o| o.state.get(crate::world::WEAPON_SET))
        .copied()
        .unwrap_or(0)
}

/// A creature's weapon set switched as `CommandSwitchWeaponSet`'s sub-action 22 does it
/// (the handler `CSSubActionHandler::SwitchWeaponSet` 0x007A1ED0, which does nothing, -3, for an owner that is not a creature, else
/// `CCCreature::ForScript_SwitchWeaponSet` 0x006A8FA0, commands.md): -1 the next set after the
/// active one, a set past the creature's two (compared unsigned) nothing. With the caller's scripts and
/// tables, so the switch's UNEQUIP and EQUIP reach the creature's script: player_core's handlers take a
/// conditioned mode off and put the item set's bonus on (#321).
pub fn switch_weapon_set(f: &mut Functions<'_>, creature: u32, set: i32) {
    let next = if set == -1 {
        (active_set(f.world, creature) + 1) % SETS
    } else {
        set
    };
    if (next as u32) < SETS as u32 {
        f.switch_weapon_set(creature, next);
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

/// What an object holds in a slot of a weapon set (a number not below the count the active one).
fn in_slot(world: &World, creature: u32, slot: i32, set: i32) -> Option<u32> {
    let o = world.get(creature)?;
    if set == active_set(world, creature) || !(0..SETS).contains(&set) || !WEAPON_SLOTS.contains(&slot) {
        o.equipped.get(&slot).copied()
    } else {
        o.weapon_sets.get(&(set, slot)).copied()
    }
}

/// What a creature holds in its active set's main and off hands, each by bitm_base's `Type` and whether its
/// `EquippableSlots` is 1, the main hand's bit alone (`CItem::IsTwoHanded`, 0x00A664C0); none for an empty hand. Over the
/// world and the tables alone.
pub(crate) fn hands_of(
    world: &World,
    data: Option<&dyn Data>,
    creature: u32,
) -> (Option<(i32, bool)>, Option<(i32, bool)>) {
    let set = active_set(world, creature);
    let of = |slot| {
        let item = in_slot(world, creature, slot, set)?;
        let base = world.get(item)?.item.as_ref()?.base_item;
        let column = |c: &str| data.and_then(|d| d.m2da_int(BITM_BASE, c, base, ""));
        Some((column("Type").unwrap_or(0), column("EquippableSlots") == Some(1)))
    };
    (of(SLOT_MAIN), of(SLOT_OFFHAND))
}

/// The hands' `Type`s (0 for an empty hand) and whether the main hand's item is two-handed: the use conditions' read
/// (combat.rs).
pub(crate) fn hand_types(world: &World, data: Option<&dyn Data>, creature: u32) -> (i32, i32, bool) {
    let (main, off) = hands_of(world, data, creature);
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
fn stat_of(data: &dyn Data, base_item: i32, material_type: i32, stat: i32) -> f32 {
    let Some(label) = data.m2da_string(ITEM_STAT_DEFINES, "Label", stat, "") else {
        return 0.0;
    };
    let value = data.m2da_float(ITEM_STATS, &label, base_item, "").unwrap_or(0.0);
    let material = data
        .m2da_int(MATERIAL_TYPES, "Material", material_type, "")
        .unwrap_or(0);
    // Any material but 0 asks materialrules (0x00753D33: `JZ` skips only 0).
    let factor = if material != 0 {
        data.m2da_float(MATERIAL_RULES, &label, material, "")
    } else {
        None
    };
    value * factor.filter(|f| *f > 0.0).unwrap_or(1.0)
}

/// The stats an item adds to its wearer's properties: each itemstatdefines row with a
/// CreatureProp, by (property, amount), the amounts not 0.
fn stats_of(data: &dyn Data, base_item: i32, material_type: i32) -> Vec<(i32, f32)> {
    let ids: Vec<i32> = match data.m2da_rows(ITEM_STAT_DEFINES, "") {
        Some(n) => (0..n)
            .filter_map(|i| data.m2da_row_id(ITEM_STAT_DEFINES, i, ""))
            .collect(),
        None => (0..=12).collect(),
    };
    ids.into_iter()
        .filter_map(|stat| {
            let property = data.m2da_int(ITEM_STAT_DEFINES, "CreatureProp", stat, "")?;
            if property <= 0 {
                return None;
            }
            let v = stat_of(data, base_item, material_type, stat);
            (v != 0.0).then_some((property, v))
        })
        .collect()
}

/// Gives a creature its template's items as its spawn does (the exe's template load calls the
/// same as `LoadItemsFromTemplate` with bReplaceInventory): the equipped ones in their slots and
/// the backpack's. `utc` is the template's resref, with or without ".utc"; nothing where the
/// functions have no data or the template is not there.
pub fn give_template_items(f: &mut Functions<'_>, creature: u32, utc: &str) {
    f.load_items_from_template(creature, utc, true);
}

/// Gives a placeable its template's items as its load does: the template's `ItemList` read by the same
/// list loader as a creature's backpack (0x00761ec0, called from `CCPlaceable`'s load of a GFF struct,
/// 0x007503a0, whose own StackSize, Droppable and Stealable the item takes), before its SPAWN. A load
/// from a save does not call this: the save's inventory is the placeable's. `utp` is the template's
/// resref, with or without ".utp".
pub fn give_placeable_items(f: &mut Functions<'_>, placeable: u32, utp: &str) {
    f.load_placeable_items(placeable, utp);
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

fn sound_cells(f: &Functions<'_>, item: u32) -> (i32, i32) {
    (
        f.base_column(item, "Type").unwrap_or(0),
        f.base_column(item, "SoundVariation").unwrap_or(0),
    )
}

/// The equip screen's `GUI.SelectedChar.EquipItem <item> <slot>` (255: the item's own slot), `EquipItemMessage`
/// (0x006BE330): the item, from wherever it is held, equipped on the creature in its active weapon set
/// (`CCCreature::Equip`) with the equip-by-player bit (0x80) set in the global item flags for the call, so the EQUIP
/// event tells the scripts the player did it. The click plays only where the equip was done. An item that is not found
/// is neither equipped nor sounded.
pub fn equip_item_gui(f: &mut Functions<'_>, creature: u32, item: u32, slot: i32) -> GuiItemMove {
    if f.world.get(item).is_none() {
        return GuiItemMove::default();
    }
    let (kind, variation) = sound_cells(f, item);
    let done = f.with_flags(EQUIP_EVENT_FLAG, |f| f.equip(creature, item, slot, -1));
    GuiItemMove {
        done,
        sound_row: done.then(|| equip_sound_row(kind, variation)),
        flash_full: false,
    }
}

/// `GUI.SelectedChar.UnequipItem <item>` (`UnequipItemMessage`, 0x006BC050): the click plays first, whatever comes of the
/// unequip; an unequip the backpack refused flashes the inventory's full overlay (`Inventory.FlashFullOverlay`). An id
/// that is not an item's (`GetItemById` 0x005D5870: an object of type 7 alone) is neither unequipped nor sounded.
pub fn unequip_item_gui(f: &mut Functions<'_>, creature: u32, item: u32) -> GuiItemMove {
    if f.world
        .get(item)
        .is_none_or(|o| o.kind != crate::world::ObjectType::Item)
    {
        return GuiItemMove::default();
    }
    let (kind, variation) = sound_cells(f, item);
    let done = f.unequip(creature, item);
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
pub fn repair_item_gui(f: &mut Functions<'_>, item: u32) -> GuiItemMove {
    let Some(data) = f.world.get_mut(item).and_then(|o| o.item.as_mut()) else {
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
pub fn equip_item(f: &mut Functions<'_>, creature: u32, item: u32, slot: i32) -> bool {
    f.equip(creature, item, slot, -1)
}

/// `CCCreature::Unequip` (0x006B7690): the item into the creature's backpack.
pub fn unequip_item(f: &mut Functions<'_>, creature: u32, item: u32) -> bool {
    f.unequip(creature, item)
}

/// The inventory's close (`GUIInventory::Close` 0x007315E0, 0x007317B9-0x0073189E): for each active party member whose
/// active set's main hand is empty and whose off hand holds anything but a shield (bitm_base `Type` 3), that item
/// is unequipped (`CCCreature::Unequip` 0x006B7690) and equipped in the main hand of the active set
/// (`CCCreature::Equip(item, 0, -1)` 0x006BC7F0), so its UNEQUIP and EQUIP reach the scripts. The unequip's result is not
/// looked at (0x00731872), and the equip is the plain one (its flags 0x52, 0x006BC83B, not the wrappers' bypass 0x100): a
/// main hand that does not take the item leaves it in the backpack.
pub fn move_lone_off_hands(f: &mut Functions<'_>) {
    for member in crate::party::members_in_order(f.world) {
        let set = active_set(f.world, member);
        let (main, off) = (
            in_slot(f.world, member, SLOT_MAIN, set),
            in_slot(f.world, member, SLOT_OFFHAND, set),
        );
        let (_, off_type, _) = hand_types(f.world, f.data, member);
        if let (None, Some(item)) = (main, off)
            && off_type != 3
        {
            f.unequip(member, item);
            f.equip(member, item, SLOT_MAIN, -1);
        }
    }
}

/// Ammunition made again for a creature's weapon sets where a load restored its equipment (made ammunition is never
/// saved): the step of every add to the equipment, for each set.
pub fn make_ammo(f: &mut Functions<'_>, creature: u32) {
    for set in 0..2 {
        f.default_ammo(creature, set);
    }
}

/// A weapon shot's Projectile Fire: the shooter's real ammunition spent one, ammunition made where the slot is empty.
pub fn shot_fired(f: &mut Functions<'_>, creature: u32) {
    f.shot_fired(creature);
}

/// `GUI.SelectedChar.DropItem <item>`: the item out of whoever holds it and destroyed (the panel's destroy;
/// `CCCreature::HandleMessage_DropItemMessage` 0x006A72E0): `ForScript_RemoveItem(item, -1)` with the global flag 0x400 set, so
/// its INVENTORY_REMOVED and UNEQUIP are delivered at once. The store's sale and purchase destroy an item the same way.
pub fn destroy_item(f: &mut Functions<'_>, item: u32) {
    f.with_flags(DELIVER_NOW, |f| f.remove_and_destroy(item));
}

/// `CCCreature::HandleMessage_DropItemMessage` (0x006A72E0) on the creature the screen shows: the item destroyed
/// ([`destroy_item`]), then the creature's quickbar step (`UpdateQuickbarUsable` 0x0071D4A0).
///
/// An id that is no item (`GetItemById` answering 0, 0x006A732A) is neither destroyed nor answered done. The removal itself
/// cannot refuse for an item that exists: `CanRemoveChecked` passes any non-null item (`ItemLocation::CanRemove`
/// answers `item != 0`), and `ForScript_RemoveItem` (0x00762100) answers success for one with no holder.
pub fn drop_item_gui(f: &mut Functions<'_>, creature: u32, item: u32) -> GuiItemMove {
    if f.item(item).is_none() {
        return GuiItemMove::default();
    }
    destroy_item(f, item);
    crate::interface::quickbar::update_quickbar_usable(f, creature);
    GuiItemMove {
        done: true,
        ..Default::default()
    }
}
