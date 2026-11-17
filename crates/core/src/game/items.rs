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

pub mod can_use;
pub(crate) mod equipment;
pub(crate) mod inventory;
pub(crate) mod item_props;
pub mod loot;
pub mod runes;
pub mod saved;
pub(crate) mod script_commands;

pub mod list_item_location;
pub mod money;
pub mod purse;
#[cfg(test)]
mod tests;

pub(crate) use inventory::NO_ITEM_LIMIT;

use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::MODIFIER;
use crate::world::state::script_variables::Locals;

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
pub const MATERIAL_TYPES: i32 = 89;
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
/// Bit 3 of the global item flags, which `ItemLocation::AddItemTo` (0x00762B90) sets around its add (`g_inventoryFlags | 8`) and
/// `ItemLocation::MoveItemToSlot` (0x00762C40) around its move (0x00762CA2); no rule ported reads it.
pub(crate) const ADD_ITEM_TO: u32 = 0x8;

/// `ItemLocation::AddItemTo` (0x00762B90): the item placed in `to`'s inventory with the global item flags |= 8 around the add
/// ([`ADD_ITEM_TO`], read by no rule ported), so an item that can stack merges onto what is there. No `can_add` test of its own: the
/// caller's flags say (0x10 skips it); what does not fit is placed. The store's close (0x007EC8B0) adds each item it took out so, under
/// the flags 0x10 (its calls at 0x007ECD6D and 0x007ECE33).
pub(crate) fn add_item_to(f: &mut crate::scripting::commands::Functions<'_>, item: u32, to: u32) -> bool {
    f.with_flags(ADD_ITEM_TO, |f| f.add_item(item, to))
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
    /// load's code does not hold, so the install's reader (`item_template`, crates/paragon/src/scripting/install_data.rs)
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
            current: crate::game::effects::NO_PROPERTY_VFX,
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
/// to its holder), and only then does `CCObject::EventHandler` (0x00698A50) destroy it (`World::next_due_event`). The caller has
/// made the destroyable test.
pub(crate) fn remove_before_destroy(world: &mut World, item: u32) {
    if world
        .get(item)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Item)
    {
        crate::scripting::commands::Functions::new(world).take_item(item);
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
        crate::game::party::item_abilities::remove_item_ability_from_members(world, id, item.ability, tag);
    }
    let Some(owner) = world.get_mut(item.owner) else {
        return;
    };
    for (p, v) in &item.applied {
        *owner.properties.entry((*p, MODIFIER)).or_insert(0.0) -= v;
    }
}

/// A creature's active weapon set (`SwitchWeaponSet`'s, combat.rs), 0 until switched.
pub(crate) fn active_set(world: &World, creature: u32) -> i32 {
    world
        .get(creature)
        .and_then(|o| o.state.get(crate::world::state::object::WEAPON_SET))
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

/// What an object holds in a slot of a weapon set, `Equipment::GetItemAt` (0x00797C00): a set not below the count (compared
/// unsigned, -1 included, 0x00797C13) is the active one (+0x10, 0x00797C18); the active set's slots are the live ones (+0x24,
/// `ItemLocation::GetItemAt` at 0x00797C2F), any other set's are that set's own storage (+0x48, `SlotItemLocation::ItemIn` at
/// 0x00797C5E), which has the three weapon slots alone (`EquipmentSet` 0x0080D390), so any other slot of it holds nothing.
fn in_slot(world: &World, creature: u32, slot: i32, set: i32) -> Option<u32> {
    let o = world.get(creature)?;
    if set == active_set(world, creature) || !(0..SETS).contains(&set) {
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
pub(crate) fn stat_of(data: &dyn Data, base_item: i32, material_type: i32, stat: i32) -> f32 {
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
fn stats_of(data: &dyn Data, base_item: i32, material_type: i32) -> Vec<(i32, f32)> {
    let ids: Vec<i32> = match data.m2da_rows(ITEM_STAT_DEFINES, "") {
        Some(n) => (0..n)
            .filter_map(|i| data.m2da_row_id(ITEM_STAT_DEFINES, i, ""))
            .collect(),
        None => (0..=12).collect(),
    };
    let material = data
        .m2da_int(MATERIAL_TYPES, "Material", material_type, "")
        .unwrap_or(0);
    ids.into_iter()
        .filter_map(|stat| {
            let property = data.m2da_int(ITEM_STAT_DEFINES, "CreatureProp", stat, "").unwrap_or(0);
            if property == 0 {
                return None;
            }
            let label = data
                .m2da_string(ITEM_STAT_DEFINES, "Label", stat, "")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let value = data.m2da_float(ITEM_STATS, &label, base_item, "").unwrap_or(0.0);
            let factor = data.m2da_float(MATERIAL_RULES, &label, material, "").unwrap_or(1.0);
            let factor = if factor <= 0.0 { 1.0 } else { factor };
            Some((property, factor * value))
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
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Item)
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
    for member in crate::game::party::membership::members_in_order(f.world) {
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
/// saved): the ammunition step of every add to the equipment (`Equipment::OnItemAdded` 0x00797D10), for each set's items.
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
    crate::gui::quickbar::update_quickbar_usable(f, creature);
    GuiItemMove {
        done: true,
        ..Default::default()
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
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::scripting::value::Value::{Int as I, Object as O, String as S};
    use crate::test_support::{call, creature, events, world};
    use std::collections::HashMap;
    use std::sync::Arc;

    use crate::scripting::commands::names::{
        CREATE_ITEM_ON_OBJECT, EQUIP_ITEM, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT,
        GET_EVENT_TARGET, GET_EVENT_TYPE, GET_ITEMS_IN_INVENTORY, REMOVE_ITEM_PROPERTY, REMOVE_ITEMS_BY_TAG,
        SET_APPEARANCE_TYPE, SET_ITEM_ABILITY_ID, SET_ITEM_INDESTRUCTIBLE, SET_ITEM_IRREMOVABLE,
        SET_ITEM_MATERIAL_TYPE, SET_ITEM_STACK_SIZE, SET_LOCAL_INT, SET_LOCAL_OBJECT, SET_MAX_INVENTORY_SIZE,
        SET_QUICKSLOT_BAR, UNEQUIP_ITEM,
    };

    use super::{EQUIP_EVENT_FLAG, EVENT_EQUIP, EVENT_INVENTORY_REMOVED};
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
        w.get_mut(item).unwrap().item = Some(data);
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
        w.get_mut(holder).unwrap().area = other;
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

    /// A resource cell, what the exe's `StackPopResource` (0x00A2F5F0) takes where a command wants a resource.
    fn resource(t: &str) -> Value {
        Value::Resource(Arc::from(t))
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
            let (w, area) = world();
            let module = w.module();
            Rig {
                w,
                area,
                rows: Rows::new(),
                scripts: Table::default().with("genev_tutorial", genev_tutorial(module)),
            }
        }

        fn with<T>(&mut self, call: impl FnOnce(&mut Functions<'_>) -> T) -> T {
            let mut f = Functions::new(&mut self.w);
            f.data = Some(&self.rows);
            f.scripts = Some(&mut self.scripts);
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
            self.w.get_mut(item).unwrap().item = Some(data);
            item
        }

        /// EquipItem (392) into `slot` of the active set: its answer.
        fn equip(&mut self, creature: u32, item: u32, slot: i32) -> bool {
            self.call(creature, EQUIP_ITEM, &[O(creature), O(item), I(slot), I(-1)]) == [I(1)]
        }

        /// UnequipItem (393): its answer.
        fn unequip(&mut self, creature: u32, item: u32) -> bool {
            self.call(creature, UNEQUIP_ITEM, &[O(creature), O(item)]) == [I(1)]
        }

        fn slot(&self, creature: u32, slot: i32) -> Option<u32> {
            self.w.get(creature).unwrap().equipped.get(&slot).copied()
        }

        fn made(&self, item: u32) -> bool {
            self.w.get(item).and_then(|o| o.item.as_ref()).is_some_and(|i| i.made)
        }

        /// The hero, the controlled creature, in a training mode whose step waits for `kind` (and the one event `event`).
        fn training(&mut self, kind: i32, event: Option<u64>) -> u32 {
            let hero = self.w.hero();
            crate::game::party::selection::set_selection(&mut self.w, hero, false);
            self.w.interface.training_mode = 2;
            self.w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting { step: 1, kind, event });
            hero
        }

        fn module_int(&self, name: &str) -> Option<i32> {
            self.w.get(self.w.module()).unwrap().locals.ints.get(name).copied()
        }

        fn module_object(&self, name: &str) -> Option<u32> {
            self.w.get(self.w.module()).unwrap().locals.objects.get(name).copied()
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
        r.w.party_state.selection.clear();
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
        r.w.interface.training_mode = 0;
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

    /// `CCCreature::Equip` (0x006BC7F0) sends the training event 1071 with the slot the item went to (0x006BCBA4), after a move
    /// done by a member of the active party (0x006BCB60): a step waiting for an equip into that slot hears it, one waiting for
    /// another slot does not (SendEvent's identity test, 0x006932C6), nor one of a creature outside the party.
    #[test]
    fn equip_0x006bc7f0_sends_training_event_1071_with_the_slot() {
        let mut r = Rig::new();
        let hero = r.training(1071, Some(0));
        let sword = r.item(SWORD);
        assert!(r.equip(hero, sword, 0));
        assert_eq!(r.module_int("kind"), Some(1071));

        let mut r = Rig::new();
        let hero = r.training(1071, Some(1));
        let sword = r.item(SWORD);
        assert!(r.equip(hero, sword, 0));
        assert_eq!(r.module_int("kind"), None, "the step waits for the off hand");

        let mut r = Rig::new();
        r.training(1071, None);
        let stranger = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.equip(stranger, sword, 0));
        assert_eq!(r.module_int("kind"), None, "not a party member");
    }

    /// `CCCreature::Equip`'s ammunition step runs before the move asks whether the slot takes the item (0x006BC87F, ahead of
    /// 0x006BC995): equipping crossbow bolts where they cannot go, with a bow that shoots arrows in the main hand, still takes
    /// the bow off into the backpack and destroys the bow's made arrows; the equip itself fails (0x006BCA49). The step's
    /// branches: not ammunition (0x006BC863: the bow), made ammunition (0x006BC876: the bow's own, equipped by MakeAmmunition,
    /// takes nothing off), a launcher of another base item (0x006BC939), an empty off hand (0x006BC957), and a main hand that
    /// shoots nothing (0x006BC927: a sword, taken off by real arrows); with no main hand (0x006BC8F9) nothing is taken off. The
    /// made arrows' destroy is `DestroyMadeAmmo` (0x006A5D63 for an empty slot, 0x006A5D72 for real arrows left).
    #[test]
    fn equip_0x006bc7f0_runs_the_ammunition_step_before_the_slot_is_asked() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        let made = r.slot(c, 2).unwrap();
        assert!(r.made(made));
        let bolts = r.item(BOLTS);
        assert!(!r.equip(c, bolts, 0), "bolts do not go in the main hand");
        assert_eq!(r.slot(c, 0), None);
        assert!(r.w.backpack(c).contains(&bow));
        assert!(r.w.get(made).is_none(), "the made arrows are destroyed");

        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 0));
        let arrows = r.item(ARROWS);
        assert!(r.equip(c, arrows, 2));
        assert_eq!(r.slot(c, 0), None, "a sword shoots nothing: off it comes");
        assert!(r.w.backpack(c).contains(&sword));
        // Real arrows over real arrows: the destroy leaves them, the move puts them out.
        let more = r.item(ARROWS);
        assert!(r.equip(c, more, 2));
        assert!(r.w.backpack(c).contains(&arrows));
    }

    /// After the move, a melee weapon (0x006BCAC6) unequips the set's real ammunition (0x006BCB26) after its own EQUIP: the
    /// creature's script hears the sword's EQUIP (11) first and the arrows' UNEQUIP (12) last, and the arrows are in the
    /// backpack. A shield (0x006BCAB8) does too; a staff (0x006BCAD4) leaves its own made ammunition (0x006BCB1C); an empty
    /// slot 2 (0x006BCB0D) has nothing to take off. A slot of 255 lets the item choose (0x006BC995), and what the slot held
    /// is put out into the backpack (0x006BCA5D).
    #[test]
    fn equip_0x006bc7f0_clears_real_ammunition_after_the_new_items_equip() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        r.w.get_mut(c).unwrap().script = "listener".into();
        r.scripts = std::mem::take(&mut r.scripts).with("listener", keep_kind(c, "last"));
        let arrows = r.item(ARROWS);
        assert!(r.equip(c, arrows, 2));
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 0));
        assert_eq!(r.slot(c, 2), None);
        assert!(r.w.backpack(c).contains(&arrows));
        assert_eq!(
            r.w.get(c).unwrap().locals.ints.get("last"),
            Some(&12),
            "UNEQUIP after EQUIP"
        );

        // A shield clears real arrows; a second sword chooses the main hand and puts the first out.
        let arrows = r.item(ARROWS);
        assert!(r.equip(c, arrows, 2));
        let shield = r.item(SHIELD);
        assert!(r.equip(c, shield, 1));
        assert_eq!(r.slot(c, 2), None);
        let second = r.item(SWORD);
        assert!(r.equip(c, second, 255));
        assert_eq!(r.slot(c, 0), Some(second));
        assert!(r.w.backpack(c).contains(&sword));

        // A staff's own made bolt stays in slot 2 after the staff's equip.
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let staff = r.item(STAFF);
        assert!(r.equip(c, staff, 0));
        let bolt = r.slot(c, 2).expect("the staff's made bolt");
        assert!(r.made(bolt));
    }

    /// `MoveItemTo` (0x00762990, 0x006BCA14) with the location {slot, set}: the item goes into the slot of the set asked for, the
    /// active one's for -1, a stowed set's for another, and the call answers done.
    #[test]
    fn equip_0x006bc7f0_puts_the_item_in_the_slot_and_set_asked() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.with(|f| f.equip(c, sword, 1, -1)));
        assert_eq!(r.slot(c, 1), Some(sword));
        let stowed = r.item(SWORD);
        assert!(r.with(|f| f.equip(c, stowed, 0, 1)));
        assert_eq!(r.w.get(c).unwrap().weapon_sets.get(&(1, 0)), Some(&stowed));
        assert_eq!(r.slot(c, 0), None, "not the active set's");
    }

    /// Slot 255 (0x006BC982): `MoveItemToSlot` (0x00762C40) lets the item choose through `Equipment::FindLocationFor`
    /// (0x00797EC0): the first slot that is empty or holds a removable item and that takes it. A sword goes to the main hand;
    /// a second goes there too, the first put out into the backpack; with the main hand's sword irremovable, the off hand.
    #[test]
    fn equip_0x006bc7f0_slot_255_lets_the_item_choose() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let first = r.item(SWORD);
        assert!(r.equip(c, first, 255));
        assert_eq!(r.slot(c, 0), Some(first));
        let second = r.item(SWORD);
        assert!(r.equip(c, second, 255));
        assert_eq!(r.slot(c, 0), Some(second), "a removable main hand is a slot to take");
        assert!(r.w.backpack(c).contains(&first));
        r.w.get_mut(second).unwrap().item.as_mut().unwrap().irremovable = true;
        assert!(r.equip(c, first, 255));
        assert_eq!(r.slot(c, 1), Some(first), "past the irremovable main hand");
        assert_eq!(r.slot(c, 0), Some(second));
    }

    /// 0x006BCA49: a slot that refuses the item is a move not done: the item stays where it was, the call answers 0, the
    /// set's real ammunition is not taken off and no training event is sent.
    #[test]
    fn equip_0x006bc7f0_refused_runs_nothing_after_the_move() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        let arrows = r.item(ARROWS);
        assert!(r.equip(hero, arrows, 2));
        // The training step set only now, so the arrows' equip above is not what it hears.
        r.training(1071, None);
        let sword = r.item(SWORD);
        assert!(!r.equip(hero, sword, 4), "a sword's EquippableSlots hold no slot 4");
        assert!(!r.w.get(hero).unwrap().equipped.values().any(|&i| i == sword));
        assert_eq!(r.w.get(sword).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert_eq!(r.slot(hero, 2), Some(arrows), "no melee clear");
        assert_eq!(r.module_int("kind"), None, "no training event");
    }

    /// 0x006BCA5D: what the slot held is moved into the creature's backpack (`ItemMove::MoveItemsTo` 0x00762FB0) under the
    /// flags |= 0x10 (0x006BCA68), so a full backpack takes it all the same.
    #[test]
    fn equip_0x006bc7f0_puts_what_the_slot_held_into_the_backpack_even_when_full() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let old = r.item(SWORD);
        assert!(r.equip(c, old, 0));
        fill_pack(&mut r, c);
        let new = r.item(SWORD);
        assert!(r.equip(c, new, 0));
        assert_eq!(r.slot(c, 0), Some(new));
        assert!(r.w.backpack(c).contains(&old), "into the full backpack");
        assert_eq!(r.w.get(old).unwrap().item.as_ref().unwrap().owner, c);
    }

    /// 0x006BC925-0x006BC939: real arrows under a bow that shoots arrows keep the bow (its Ammo is their base item); the bow's
    /// made arrows are destroyed (`DestroyMadeAmmo`, 0x006BC87F) and the real ones take slot 2. Under a sword, which shoots
    /// nothing, the main hand and then the off hand are unequipped, both read first (0x006BC8B3, 0x006BC8EA).
    #[test]
    fn equip_0x006bc7f0_real_ammunition_keeps_its_launcher_and_takes_off_both_hands_otherwise() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        let made = r.slot(c, 2).unwrap();
        let arrows = r.item(ARROWS);
        assert!(r.equip(c, arrows, 2));
        assert_eq!(r.slot(c, 0), Some(bow), "the bow shoots them");
        assert!(r.w.get(made).is_none(), "its made arrows destroyed");
        assert_eq!(r.slot(c, 2), Some(arrows));

        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 0));
        let shield = r.item(SHIELD);
        assert!(r.equip(c, shield, 1));
        let arrows = r.item(ARROWS);
        assert!(r.equip(c, arrows, 2));
        assert_eq!((r.slot(c, 0), r.slot(c, 1)), (None, None));
        assert!(r.w.backpack(c).contains(&sword) && r.w.backpack(c).contains(&shield));
        assert_eq!(r.slot(c, 2), Some(arrows));
    }

    /// 0x006BCBCD: done or refused, the creature's quickbar takes one `UpdateQuickbarUsable` step, its cursor moved on.
    #[test]
    fn equip_0x006bc7f0_steps_the_quickbar_done_or_not() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        crate::game::party::selection::set_selection(&mut r.w, hero, false);
        let mut bar = crate::gui::quickbar::Quickbar::default();
        // Enough slots that no step in the test reaches the bar's end and wraps the cursor.
        for n in 0..8 {
            bar.slots.insert((0, n), QuickSlot::ability(POTION_ABILITY));
        }
        r.w.interface.quickbars.insert(hero, bar);
        r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, hero));
        let cursor = |r: &Rig| r.w.interface.quickbar_cursor.get(&hero).copied().unwrap_or(0);
        let sword = r.item(SWORD);
        let before = cursor(&r);
        assert!(r.with(|f| f.equip(hero, sword, 0, -1)));
        assert_eq!(cursor(&r), before + 1, "a move done");
        let other = r.item(SWORD);
        let before = cursor(&r);
        assert!(!r.with(|f| f.equip(hero, other, 4, -1)));
        assert_eq!(cursor(&r), before + 1, "a move refused");
    }

    /// 0x006BC83B: the flags carry 0x52 for the call, so the item the slot held, put into the party's backpack, is not marked
    /// newly acquired (0x40, `NO_NEW_MARK`); 0x006BCBF4: the flags are put back as they were.
    #[test]
    fn equip_0x006bc7f0_holds_the_flags_0x52_and_restores_them() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        let old = r.item(SWORD);
        assert!(r.equip(hero, old, 0));
        r.w.inventory_flags = super::NO_MERGE;
        let new = r.item(SWORD);
        assert!(r.equip(hero, new, 0));
        assert!(r.w.backpack(hero).contains(&old));
        assert!(
            !r.w.get(old).unwrap().item.as_ref().unwrap().newly_acquired,
            "no new mark"
        );
        assert_eq!(r.w.inventory_flags, super::NO_MERGE);
    }

    /// `CCCreature::Unequip` (0x006B7690) sends the training event 1070 with the slot the item left (0x006B788D), after a
    /// move done by a member of the active party; a creature outside it (0x006B784B) sends nothing.
    #[test]
    fn unequip_0x006b7690_sends_training_event_1070_with_the_slot() {
        let mut r = Rig::new();
        let hero = r.training(1070, Some(0));
        let sword = r.item(SWORD);
        assert!(r.equip(hero, sword, 0));
        assert!(r.unequip(hero, sword));
        assert_eq!(r.module_int("kind"), Some(1070));

        let mut r = Rig::new();
        r.training(1070, None);
        let stranger = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.equip(stranger, sword, 0));
        assert!(r.unequip(stranger, sword));
        assert_eq!(r.module_int("kind"), None);
    }

    /// The creature's script for the on-equip's event: its type, ints 0 and 1, object 0 and creator kept on the creature
    /// (64, 108, 109, 111, 113, 117).
    fn keep_equip(on: u32) -> Vec<Op> {
        let mut ops = keep_kind(on, "kind");
        for (index, name) in [(0, "int0"), (1, "int1")] {
            ops.extend([
                Op::Const(I(index)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Const(text(name)),
                Op::Const(O(on)),
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
            ]);
        }
        ops.extend([
            Op::Const(I(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            },
            Op::Const(text("object0")),
            Op::Const(O(on)),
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
            Op::Const(O(on)),
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
        ]);
        ops
    }

    /// A creature whose script keeps what its last event carried ([`keep_equip`]).
    fn recording(r: &mut Rig) -> u32 {
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        r.w.get_mut(c).unwrap().script = "recorder".into();
        r.scripts = std::mem::take(&mut r.scripts).with("recorder", keep_equip(c));
        c
    }

    /// `OnItemEquipped` (0x006C16E0, 0x006C18D2-0x006C196F): EQUIP (11) delivered at once to the creature, its creator the
    /// creature (+0x24 of the event), object 0 the item, int 0 the slot and int 1 bit 7 of the global inventory flags
    /// (`SHR EBX, 0x7` / `AND BL, 0x1`).
    #[test]
    fn on_item_equipped_0x006c16e0_delivers_equip_with_the_slot_and_the_flags_bit_7() {
        let mut r = Rig::new();
        let c = recording(&mut r);
        let int = |r: &Rig, name: &str| r.w.get(c).unwrap().locals.ints.get(name).copied();
        let object = |r: &Rig, name: &str| r.w.get(c).unwrap().locals.objects.get(name).copied();
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 1));
        assert_eq!(int(&r, "kind"), Some(EVENT_EQUIP));
        assert_eq!((int(&r, "int0"), int(&r, "int1")), (Some(1), Some(0)));
        assert_eq!(object(&r, "object0"), Some(sword));
        assert_eq!(object(&r, "creator"), Some(c));
        r.w.inventory_flags |= EQUIP_EVENT_FLAG;
        let other = r.item(SWORD);
        assert!(r.equip(c, other, 0));
        assert_eq!(object(&r, "object0"), Some(other));
        assert_eq!((int(&r, "int0"), int(&r, "int1")), (Some(0), Some(1)));
    }

    /// `EquipItemMessage` (0x006BE330) sets bit 0x80 of the global flags around its `Equip` (0x006BE3DB), so the EQUIP event's int 1
    /// is 1, the player's equip; the flags are put back as they were after it (0x006BE43A), a bit already set kept.
    #[test]
    fn equip_item_message_0x006be330_equips_as_the_player_and_restores_the_flags() {
        let mut r = Rig::new();
        let c = recording(&mut r);
        r.w.inventory_flags = super::NO_MERGE;
        let sword = r.item(SWORD);
        assert!(r.with(|f| super::equip_item_gui(f, c, sword, 0)).done);
        let int = |r: &Rig, name: &str| r.w.get(c).unwrap().locals.ints.get(name).copied();
        assert_eq!(int(&r, "kind"), Some(EVENT_EQUIP));
        assert_eq!(int(&r, "int1"), Some(1), "the player's equip");
        assert_eq!(r.w.inventory_flags, super::NO_MERGE);
    }

    /// 0x006C18B1: a creature with event 11 switched off (`IsEventEnabled`) hears no EQUIP; 0x006C18C5: made ammunition
    /// (item +0x5D0) raises none.
    #[test]
    fn on_item_equipped_0x006c16e0_raises_no_equip_switched_off_or_for_made_ammunition() {
        let mut r = Rig::new();
        let c = recording(&mut r);
        r.w.set_event_enabled(c, EVENT_EQUIP, false);
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 0));
        assert_eq!(r.slot(c, 0), Some(sword));
        assert_eq!(r.w.get(c).unwrap().locals.ints.get("kind"), None);

        let mut r = Rig::new();
        let c = recording(&mut r);
        let arrows = r.item(ARROWS);
        r.w.get_mut(arrows).unwrap().item.as_mut().unwrap().made = true;
        assert!(r.with(|f| f.equip(c, arrows, 2, -1)));
        assert_eq!(r.slot(c, 2), Some(arrows));
        assert_eq!(r.w.get(c).unwrap().locals.ints.get("kind"), None);
    }

    /// `OnItemUnequipped` (0x006C19F0, 0x006C1B2D-0x006C1B7D): UNEQUIP (12) delivered at once to the creature, its creator the
    /// creature, object 0 the item and int 0 the slot; no int 1 is set, so the flags' bit 7 does not reach it and the
    /// script reads 0 there.
    #[test]
    fn on_item_unequipped_0x006c19f0_delivers_unequip_with_the_slot_alone() {
        let mut r = Rig::new();
        let c = recording(&mut r);
        let int = |r: &Rig, name: &str| r.w.get(c).unwrap().locals.ints.get(name).copied();
        let object = |r: &Rig, name: &str| r.w.get(c).unwrap().locals.objects.get(name).copied();
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 1));
        r.w.inventory_flags |= EQUIP_EVENT_FLAG;
        assert!(r.unequip(c, sword));
        assert_eq!(int(&r, "kind"), Some(super::EVENT_UNEQUIP));
        assert_eq!((int(&r, "int0"), int(&r, "int1")), (Some(1), Some(0)));
        assert_eq!(object(&r, "object0"), Some(sword));
        assert_eq!(object(&r, "creator"), Some(c));
    }

    /// 0x006C1ADE: a creature with event 12 switched off hears no UNEQUIP; 0x006C1AF2: made ammunition raises none.
    #[test]
    fn on_item_unequipped_0x006c19f0_raises_no_unequip_switched_off_or_for_made_ammunition() {
        let mut r = Rig::new();
        let c = recording(&mut r);
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 0));
        r.w.set_event_enabled(c, super::EVENT_UNEQUIP, false);
        assert!(r.unequip(c, sword));
        assert_eq!(r.w.get(c).unwrap().locals.ints.get("kind"), Some(&EVENT_EQUIP));

        let mut r = Rig::new();
        let c = recording(&mut r);
        let arrows = r.item(ARROWS);
        r.w.get_mut(arrows).unwrap().item.as_mut().unwrap().made = true;
        assert!(r.with(|f| f.equip(c, arrows, 2, -1)));
        assert!(r.with(|f| f.unequip(c, arrows)));
        assert_eq!(r.w.get(c).unwrap().locals.ints.get("kind"), None);
    }

    /// The two-hander's unequip of the off hand is `CCCreature::Unequip` (0x006B7690, CALL at 0x006C174E): for a member of the
    /// active party it sends the training event 1070 with the slot left, 1 (0x006B788D).
    #[test]
    fn on_item_equipped_0x006c16e0_unequips_the_off_hand_through_unequip_with_its_training_event() {
        let mut r = Rig::new();
        let hero = r.training(1070, Some(1));
        let shield = r.item(SHIELD);
        assert!(r.equip(hero, shield, 1));
        assert_eq!(r.module_int("kind"), None);
        let bow = r.item(BOW);
        assert!(r.equip(hero, bow, 0));
        assert_eq!(r.slot(hero, 1), None);
        assert!(r.w.backpack(hero).contains(&shield));
        assert_eq!(r.module_int("kind"), Some(1070));
    }

    /// Nothing in `CCCreature::Unequip` asks that the item is worn (0x006B776B): UnequipItem of an item in a chest moves it into
    /// the creature's backpack and answers 1; one already there is a move done with nothing moved; a loose item, in no location
    /// (0x006B7708), is moved too.
    #[test]
    fn unequip_0x006b7690_moves_an_item_not_worn_into_the_backpack() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, Vec3::ZERO);
        let sword = r.item(SWORD);
        r.w.get_mut(sword).unwrap().item.as_mut().unwrap().owner = chest;
        r.w.get_mut(chest).unwrap().inventory.push(sword);
        assert!(r.unequip(c, sword));
        assert!(r.w.backpack(c).contains(&sword));
        assert!(!r.w.get(chest).unwrap().inventory.contains(&sword));
        assert!(r.unequip(c, sword), "already in the backpack");
        let loose = r.item(SHIELD);
        assert!(r.unequip(c, loose));
        assert!(r.w.backpack(c).contains(&loose));
    }

    /// The slot `SendEvent(0x42E, slot)` carries (0x006B788D) is the item's location key's (0x006B7710): a worn item's own, and
    /// for an item in a backpack or a chest 0xFF, which `ListItemLocation::FindItemLocation` (0x007CAA00) writes beside the
    /// item's index in the list (key +0, 0x007CAA3E) and its `StackingGroupID` (key +4, item +0x600). Neither of those is an
    /// owner, so what the item's holder or group is does not change the slot: a step waiting for slot 255 hears an item taken
    /// from a chest, whatever its group, and one waiting for the main hand does not.
    #[test]
    fn unequip_0x006b7690_sends_slot_0xff_for_an_item_in_a_list_location() {
        for (waits, heard) in [(255u64, true), (0, false)] {
            let mut r = Rig::new();
            let hero = r.training(1070, Some(waits));
            let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, Vec3::ZERO);
            let sword = r.item(SWORD);
            let data = r.w.get_mut(sword).unwrap().item.as_mut().unwrap();
            data.owner = chest;
            data.props.stacking_group = 3.0;
            r.w.get_mut(chest).unwrap().inventory.push(sword);
            assert!(r.unequip(hero, sword));
            assert_eq!(r.module_int("kind").is_some(), heard, "step waiting for slot {waits}");
        }
    }

    /// After a move done, real ammunition (0x006B77A7) with a launcher in the set's main hand (0x006B77E1) whose `Ammo` is not 0
    /// (0x006B7813) has ammunition made in its place: taking real arrows off a bow leaves made arrows; with a sword in the main
    /// hand, or none, nothing is made. Made ammunition unequipped is destroyed (0x006B773D).
    #[test]
    fn unequip_0x006b7690_makes_ammunition_for_the_launcher() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        let arrows = r.item(ARROWS);
        assert!(r.equip(c, arrows, 2));
        assert!(r.unequip(c, arrows));
        let made = r.slot(c, 2).expect("made arrows in their place");
        assert!(r.made(made));
        assert!(r.unequip(c, made));
        assert!(r.w.get(made).is_none());

        for main in [Some(SWORD), None] {
            let mut r = Rig::new();
            let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
            if let Some(base) = main {
                let item = r.item(base);
                assert!(r.equip(c, item, 0));
            }
            let arrows = r.item(ARROWS);
            assert!(r.equip(c, arrows, 2));
            assert!(r.unequip(c, arrows));
            assert_eq!(r.slot(c, 2), None);
        }
    }

    /// A backpack that refuses the item (`MoveItemTo` 0x00762990's `CanAddChecked`) leaves it worn: the move is not done
    /// (0x006B7797), UnequipItem answers 0, and no ammunition is made.
    #[test]
    fn unequip_0x006b7690_refused_by_a_full_backpack_leaves_the_item_worn() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 0));
        // SetMaxInventorySize(1) (405) and one item in the pack.
        r.call(c, SET_MAX_INVENTORY_SIZE, &[I(1), O(c)]);
        let other = r.item(BOLTS);
        r.w.get_mut(other).unwrap().item.as_mut().unwrap().owner = c;
        r.w.get_mut(c).unwrap().inventory.push(other);
        assert!(!r.unequip(c, sword));
        assert_eq!(r.slot(c, 0), Some(sword));
    }

    /// The pack's room for one item: SetMaxInventorySize(1) (405) and a bolt already in it, so the backpack refuses the next.
    /// The bolt has a tag and resref of its own, so no item of [`Rig::item`]'s (all "i") stacks or merges onto it.
    fn fill_pack(r: &mut Rig, c: u32) {
        r.call(c, SET_MAX_INVENTORY_SIZE, &[I(1), O(c)]);
        let other = r.item(BOLTS);
        if let Some(o) = r.w.get_mut(other) {
            o.tag = "filler".into();
            o.resref = "filler".into();
        }
        r.w.get_mut(other).unwrap().item.as_mut().unwrap().owner = c;
        let pack = r.w.pack_of(c);
        r.w.get_mut(pack).unwrap().inventory.push(other);
    }

    /// `MoveItemToSlot` (0x00762C40) into the backpack (+0xBF0, 0x006B776B): a worn item leaves its slot for the creature's
    /// backpack and the call answers done.
    #[test]
    fn unequip_0x006b7690_moves_a_worn_item_into_the_backpack() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 0));
        assert!(r.unequip(c, sword));
        assert_eq!(r.slot(c, 0), None);
        assert!(r.w.backpack(c).contains(&sword));
        assert_eq!(r.w.get(sword).unwrap().item.as_ref().unwrap().owner, c);
    }

    /// 0x006B773D: made ammunition is not moved: the set's made ammunition is destroyed (`DestroyMadeAmmo` 0x006A5CD0) and the
    /// move is marked done (0x006B7747), so nothing of it reaches the backpack.
    #[test]
    fn unequip_0x006b7690_destroys_made_ammunition_and_answers_done() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        let made = r.slot(c, 2).expect("the bow's made arrows");
        assert!(r.made(made));
        assert!(r.unequip(c, made));
        assert!(r.w.get(made).is_none(), "destroyed");
        assert_eq!(r.slot(c, 2), None);
        assert!(!r.w.backpack(c).contains(&made));
    }

    /// 0x006B7797: a move the backpack refuses makes no ammunition and sends no training event: real arrows on a bow stay in
    /// their slot, none made, and a step waiting for 1070 hears nothing.
    #[test]
    fn unequip_0x006b7690_refused_makes_no_ammunition_and_sends_no_training_event() {
        let mut r = Rig::new();
        let hero = r.training(1070, None);
        let bow = r.item(BOW);
        assert!(r.equip(hero, bow, 0));
        let arrows = r.item(ARROWS);
        assert!(r.equip(hero, arrows, 2));
        assert!(!r.made(arrows));
        fill_pack(&mut r, hero);
        assert!(!r.unequip(hero, arrows));
        assert_eq!(
            r.slot(hero, 2),
            Some(arrows),
            "left where it was, nothing made in its place"
        );
        assert!(!r.made(arrows));
        assert_eq!(r.module_int("kind"), None, "no training event");
    }

    /// 0x006B789F: done or refused, the creature's quickbar takes one `UpdateQuickbarUsable` step, its cursor moved on.
    #[test]
    fn unequip_0x006b7690_steps_the_quickbar_done_or_not() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        crate::game::party::selection::set_selection(&mut r.w, hero, false);
        let mut bar = crate::gui::quickbar::Quickbar::default();
        // Enough slots that no step in the test reaches the bar's end and wraps the cursor.
        for n in 0..8 {
            bar.slots.insert((0, n), QuickSlot::ability(POTION_ABILITY));
        }
        r.w.interface.quickbars.insert(hero, bar);
        r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, hero));
        let cursor = |r: &Rig| r.w.interface.quickbar_cursor.get(&hero).copied().unwrap_or(0);
        let sword = r.item(SWORD);
        assert!(r.with(|f| f.equip(hero, sword, 0, -1)));
        let before = cursor(&r);
        assert!(r.with(|f| f.unequip(hero, sword)));
        assert_eq!(cursor(&r), before + 1, "a move done");
        assert!(r.with(|f| f.equip(hero, sword, 0, -1)));
        fill_pack(&mut r, hero);
        let before = cursor(&r);
        assert!(!r.with(|f| f.unequip(hero, sword)));
        assert_eq!(cursor(&r), before + 1, "a move refused");
    }

    /// 0x006B76DC: the global flags carry 0x42 for the call, so the party's add marks nothing newly acquired (`NO_NEW_MARK`);
    /// 0x006B78A8: they are put back as they were, a bit already set kept and none of 0x42 left.
    #[test]
    fn unequip_0x006b7690_holds_the_flags_0x42_and_restores_them() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        r.w.inventory_flags = super::NO_CAN_ADD;
        let sword = r.item(SWORD);
        assert!(r.unequip(hero, sword));
        assert!(r.w.backpack(hero).contains(&sword));
        assert!(
            !r.w.get(sword).unwrap().item.as_ref().unwrap().newly_acquired,
            "no new mark"
        );
        assert_eq!(r.w.inventory_flags, super::NO_CAN_ADD);
        // The fixture: the same add without the flags marks it.
        let other = r.item(SWORD);
        assert!(r.with(|f| f.add_item(other, hero)));
        assert!(r.w.get(other).unwrap().item.as_ref().unwrap().newly_acquired);
    }

    /// `MakeAmmunition` (0x006A0750) loads its base item's bitm_base `DefaultResource` template over the item it makes
    /// (0x006A0855), so the made arrows carry the template's fields (its tag here), still made and not droppable; and it equips
    /// them through `CCCreature::Equip` with the flags as they are (0x006A08D3), so the equipment's `CanEquipItemInSlot` asks
    /// whether the creature may use them: a damaged template's arrows are not equipped. With no DefaultResource (0x006A0832)
    /// the made item is the bare base item (the other tests' bows).
    #[test]
    fn make_ammunition_0x006a0750_loads_the_default_resource_and_asks_the_slot() {
        let mut r = Rig::new();
        r.rows
            .strings
            .insert((6, "DefaultResource", ARROWS), "gen_im_arrow".into());
        r.rows.templates.insert(
            "gen_im_arrow".into(),
            ItemTemplate {
                base_item: ARROWS,
                stack: 1,
                tag: "gen_im_arrow_tag".into(),
                ability: -1,
                ..Default::default()
            },
        );
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        let made = r.slot(c, 2).expect("arrows made for the bow");
        let o = r.w.get(made).unwrap();
        assert_eq!(o.tag, "gen_im_arrow_tag");
        let data = o.item.as_ref().unwrap();
        assert!(data.made && !data.droppable);

        let mut r = Rig::new();
        r.rows
            .strings
            .insert((6, "DefaultResource", ARROWS), "gen_im_arrow".into());
        r.rows.templates.insert(
            "gen_im_arrow".into(),
            ItemTemplate {
                base_item: ARROWS,
                stack: 1,
                damaged: true,
                // A template with no Tag makes an item with an empty tag (`CCItem::LoadTemplate` 0x00755820): its own here.
                tag: "damaged_arrow_tag".into(),
                ability: -1,
                ..Default::default()
            },
        );
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        assert_eq!(
            r.slot(c, 2),
            None,
            "the creature cannot use damaged arrows: none equipped"
        );
        // MakeAmmunition ignores Equip's answer (0x006A08D3, then the end at 0x006A08EC): the arrows made are left unheld, not
        // destroyed, held by no one and in no slot or pack.
        let left =
            r.w.by_tag("damaged_arrow_tag", 0)
                .expect("the arrows made are not destroyed");
        assert!(!r.w.backpack(c).contains(&left));
        assert!(r.w.get(c).unwrap().equipped.values().all(|&i| i != left));
        assert_eq!(r.w.get(left).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
    }

    /// `DestroyMadeAmmo` (0x006A5CD0) does nothing under the global flag 0x200 (0x006A5D0E), the flag a weapon-set switch holds:
    /// an EQUIP handler of the switch that unequips the made arrows leaves them in their slot (Unequip still answers done).
    #[test]
    fn destroy_made_ammo_0x006a5cd0_keeps_made_ammunition_under_a_switch() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        let made = r.slot(c, 2).unwrap();
        // The switch to set 1 and back; on the way back the EQUIP handler unequips the made arrows (UnequipItem 393).
        r.w.get_mut(c).unwrap().script = "on_equip".into();
        let ops = vec![
            Op::Const(O(made)),
            Op::Const(O(c)),
            Op::Action {
                command: UNEQUIP_ITEM,
                args: 2,
            },
        ];
        r.scripts = std::mem::take(&mut r.scripts).with("on_equip", ops);
        r.with(|f| crate::game::items::switch_weapon_set(f, c, 1));
        r.with(|f| crate::game::items::switch_weapon_set(f, c, 0));
        assert!(
            r.w.get(made).is_some(),
            "made arrows survive an unequip inside the switch"
        );
        // Outside the switch the same unequip destroys them.
        assert!(r.unequip(c, made));
        assert!(r.w.get(made).is_none());
    }

    /// A rig with one template, "blade": a sword whose own Tag is `tag`; and a creature to hold what is made.
    fn blade_rig(tag: &str) -> (Rig, u32) {
        let mut r = Rig::new();
        r.rows.templates.insert(
            "blade".into(),
            ItemTemplate {
                base_item: SWORD,
                stack: 1,
                tag: tag.into(),
                ability: -1,
                ..Default::default()
            },
        );
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        (r, c)
    }

    /// CreateItemOnObject (212) of one "blade" onto `c` with `tag`: the item made.
    fn create_blade(r: &mut Rig, c: u32, tag: &str) -> u32 {
        let made = r.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[resource("blade"), O(c), I(1), text(tag), I(0), I(1)],
        );
        let [O(item)] = made[..] else { panic!("{made:?}") };
        item
    }

    /// `CCItem::CreateFromTemplate` (0x00757EB0) makes an item and loads the named template over it (`LoadTemplate` through
    /// the slot +0x1C0, 0x00757F1E): the item answered is an item with the template's fields and resref.
    #[test]
    fn create_from_template_0x00757eb0_makes_an_item_of_the_template() {
        let (mut r, c) = blade_rig("blade_tag");
        let item = create_blade(&mut r, c, "");
        assert_ne!(item, OBJECT_INVALID);
        let o = r.w.get(item).unwrap();
        assert_eq!(o.kind, ObjectType::Item);
        assert_eq!(o.item.as_ref().unwrap().base_item, SWORD);
        assert_eq!(o.tag, "blade_tag");
    }

    /// Where the template does not load (0x00757F22), the item made is destroyed (its slot 0 with 1, 0x00757FA8) and none is
    /// answered (0x00757FAA): no object is left behind.
    #[test]
    fn create_from_template_0x00757eb0_leaves_nothing_without_a_template() {
        let (mut r, c) = blade_rig("blade_tag");
        let before = r.w.ids().len();
        let made = r.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[resource("nothing"), O(c), I(1), text("named"), I(0), I(1)],
        );
        assert_eq!(made, [O(OBJECT_INVALID)]);
        assert_eq!(r.w.ids().len(), before);
        assert!(r.w.backpack(c).is_empty());
        assert_eq!(r.w.by_tag("named", 0), None);
    }

    /// An empty tag (its length +0x14 is 0, 0x00757F28) skips the tag step: the item keeps the template's own Tag, which the
    /// load read (it is called with no tag, 0x00757F0F), and is found by it.
    #[test]
    fn create_from_template_0x00757eb0_with_no_tag_keeps_the_templates() {
        let (mut r, c) = blade_rig("blade_tag");
        let item = create_blade(&mut r, c, "");
        assert_eq!(r.w.get(item).unwrap().tag, "blade_tag");
        assert_eq!(r.w.by_tag("blade_tag", 0), Some(item));
    }

    /// A tag given replaces the template's (SetTag 0x00757F65): the item is found by the new tag and not by the old, and it
    /// goes before every other object of that tag (its entry removed at 0x00757F59 and inserted at the lower bound of the tag,
    /// 0x00757F85).
    #[test]
    fn create_from_template_0x00757eb0_registers_the_given_tag_as_the_newest() {
        let (mut r, c) = blade_rig("blade_tag");
        let older = r.w.add(ObjectType::Placeable, "named", "chest", r.area, Vec3::ZERO);
        let item = create_blade(&mut r, c, "named");
        assert_eq!(r.w.get(item).unwrap().tag, "named");
        assert_eq!(r.w.by_tag("named", 0), Some(item));
        assert_eq!(r.w.by_tag("named", 1), Some(older));
        assert_eq!(r.w.by_tag("blade_tag", 0), None);
    }

    /// `CCObject::SetTag` (0x00696590) takes "player" only for the hero: an item asked for it keeps its template's tag, and the
    /// re-registration (0x00757F85) still runs under that tag, so the item is the newest of it.
    #[test]
    fn create_from_template_0x00757eb0_refuses_player_for_an_item() {
        let (mut r, c) = blade_rig("blade_tag");
        let first = create_blade(&mut r, c, "");
        let item = create_blade(&mut r, c, "player");
        assert_eq!(r.w.get(item).unwrap().tag, "blade_tag");
        assert_eq!(r.w.by_tag("blade_tag", 0), Some(item));
        assert_eq!(r.w.by_tag("blade_tag", 1), Some(first));
        assert!(r.w.tagged("player").iter().all(|&o| o != item));
    }

    /// A rig with two templates, "quiver" (arrows, which stack to 99, its own stack 20) and "blade" (a sword, which does
    /// not stack, its own Tag "blade_tag"); and a creature to hold what is made.
    fn quiver_rig() -> (Rig, u32) {
        let (mut r, c) = blade_rig("blade_tag");
        r.rows.templates.insert(
            "quiver".into(),
            ItemTemplate {
                base_item: ARROWS,
                stack: 20,
                ability: -1,
                ..Default::default()
            },
        );
        (r, c)
    }

    /// The stacks of the items `CCItem::CreateItemsFromTemplate` (0x007595A0) makes of `resref` for `count`, in its order.
    fn stacks_made(r: &mut Rig, resref: &str, count: i32) -> Vec<i32> {
        let items = r.with(|f| f.items_from_template(resref, count));
        items
            .iter()
            .map(|&i| r.w.get(i).unwrap().item.as_ref().unwrap().stack)
            .collect()
    }

    /// No template (`CreateFromTemplate` answers none, 0x007595DF): no item is made, and CreateItemOnObject answers none.
    #[test]
    fn create_items_from_template_0x007595a0_makes_nothing_without_a_template() {
        let (mut r, c) = quiver_rig();
        let before = r.w.ids().len();
        assert!(r.with(|f| f.items_from_template("nothing", 3)).is_empty());
        assert_eq!(r.w.ids().len(), before);
        let none = r.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[resource("nothing"), O(c), I(3), text(""), I(0), I(1)],
        );
        assert_eq!(none, [O(OBJECT_INVALID)]);
        assert!(r.w.backpack(c).is_empty());
    }

    /// A count of 1 or less (0x00759612 JLE) is the one item, its stack the template's own, even for an item that stacks.
    #[test]
    fn create_items_from_template_0x007595a0_keeps_the_templates_stack_for_one() {
        let (mut r, c) = quiver_rig();
        assert_eq!(stacks_made(&mut r, "quiver", 1), [20]);
        assert_eq!(stacks_made(&mut r, "quiver", 0), [20]);
        let one = r.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[resource("quiver"), O(c), I(1), text(""), I(0), I(1)],
        );
        let [O(one)] = one[..] else { panic!("{one:?}") };
        assert_eq!(r.w.get(one).unwrap().item.as_ref().unwrap().stack, 20);
    }

    /// A count above 1 of an item that stacks: full stacks of the base item's StackSize while the rest is above it
    /// (0x0075963A, 0x00759651), then the rest on the last (0x007596BD); a count within the StackSize is one item of that
    /// count, over the template's own stack.
    #[test]
    fn create_items_from_template_0x007595a0_splits_a_stacking_count_into_full_stacks_and_the_rest() {
        let (mut r, _) = quiver_rig();
        assert_eq!(stacks_made(&mut r, "quiver", 150), [99, 51]);
        assert_eq!(stacks_made(&mut r, "quiver", 250), [99, 99, 52]);
        assert_eq!(stacks_made(&mut r, "quiver", 30), [30]);
        assert_eq!(stacks_made(&mut r, "quiver", 2), [2]);
    }

    /// A count that is a multiple of the StackSize leaves no empty stack: a rest equal to the StackSize is the last item's
    /// (0x00759638 JLE).
    #[test]
    fn create_items_from_template_0x007595a0_a_multiple_of_the_stack_size_ends_on_a_full_stack() {
        let (mut r, _) = quiver_rig();
        assert_eq!(stacks_made(&mut r, "quiver", 99), [99]);
        assert_eq!(stacks_made(&mut r, "quiver", 198), [99, 99]);
    }

    /// A count above 1 of an item that does not stack (0x00759621) is that many items, each with the template's stack
    /// (0x007596C5..0x00759719).
    #[test]
    fn create_items_from_template_0x007595a0_makes_count_items_of_one_that_does_not_stack() {
        let (mut r, c) = quiver_rig();
        assert_eq!(stacks_made(&mut r, "blade", 3), [1, 1, 1]);
        r.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[resource("blade"), O(c), I(3), text(""), I(0), I(1)],
        );
        assert_eq!(r.w.backpack(c).len(), 3);
    }

    /// Each further item is a copy of the first (`CopyFrom` 0x007589D0 at 0x00759698 and 0x00759706) with its second argument
    /// 0, so it has none of the script variables the template gave the first; the first keeps them. Alike for items that
    /// stack and for items that do not.
    #[test]
    fn create_items_from_template_0x007595a0_copies_have_none_of_the_templates_variables() {
        let (mut r, _) = quiver_rig();
        for resref in ["blade", "quiver"] {
            r.rows
                .templates
                .get_mut(resref)
                .unwrap()
                .locals
                .ints
                .insert("x".into(), 1);
        }
        for (resref, count) in [("blade", 3), ("quiver", 150)] {
            let items = r.with(|f| f.items_from_template(resref, count));
            assert!(items.len() > 1, "{resref}");
            assert_eq!(r.w.get(items[0]).unwrap().locals.ints.get("x"), Some(&1), "{resref}");
            for &copy in &items[1..] {
                assert!(r.w.get(copy).unwrap().locals.ints.get("x").is_none(), "{resref}");
            }
        }
    }

    /// Each further item is a copy of the first (`CCItem_copy` 0x00756DA0, `CopyFrom` 0x007589D0), which carries the tag the
    /// first was given (0x00757F65): every item made carries the tag, of a stacking and of a non-stacking template.
    #[test]
    fn create_items_from_template_0x007595a0_copies_carry_the_given_tag() {
        let (mut r, c) = quiver_rig();
        r.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[resource("blade"), O(c), I(3), text("named"), I(0), I(1)],
        );
        r.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[resource("quiver"), O(c), I(150), text("named"), I(0), I(1)],
        );
        let held = r.w.backpack(c).to_vec();
        assert_eq!(held.len(), 5);
        for item in held {
            let o = r.w.get(item).unwrap();
            assert_eq!(o.kind, ObjectType::Item);
            assert_eq!(o.tag, "named");
        }
    }

    /// The first item made is first in the list (0x00759602) and the copies follow in the order made (0x007596A6,
    /// 0x00759712): CreateItemOnObject answers the list's back (`VectorBackOrDefault` 0x0066DF50 at 0x0067385E), the last
    /// copy, the stack holding the rest; the full stack made first is the other.
    #[test]
    fn create_items_from_template_0x007595a0_lists_the_first_item_first() {
        let (mut r, c) = quiver_rig();
        let made = r.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[resource("quiver"), O(c), I(150), text(""), I(0), I(1)],
        );
        let [O(last)] = made[..] else { panic!("{made:?}") };
        assert_eq!(r.w.get(last).unwrap().item.as_ref().unwrap().stack, 51);
        let rest: Vec<i32> =
            r.w.backpack(c)
                .iter()
                .filter(|&&i| i != last)
                .map(|&i| r.w.get(i).unwrap().item.as_ref().unwrap().stack)
                .collect();
        assert_eq!(rest, [99]);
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
        r.w.interface.quickbars.insert(hero, bar);
        // The bar is rebuilt each frame by the creature's update (`RefreshIsInParty` 0x006BD4D0): its item instances exist.
        r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, hero));
        let errors = |w: &World| -> Vec<i32> {
            let bar = &w.interface.quickbars[&hero];
            (0..3)
                .map(|n| bar.error(POTION_ABILITY, &format!("potion{n}")))
                .collect()
        };
        for _ in 0..2 {
            r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, hero));
            assert_eq!(errors(&r.w), [-1, -1, -1], "nothing shown before the cycle ends");
        }
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, hero));
        assert_eq!(errors(&r.w), [crate::game::combat::ability::REASON_NO_ITEM; 3]);

        // Another creature's bar, neither controlled nor selected, is left as it is.
        let other = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let mut bar = crate::gui::quickbar::Quickbar::default();
        bar.slots.insert((0, 0), QuickSlot::ability(POTION_ABILITY));
        r.w.interface.quickbars.insert(other, bar);
        r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, other));
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, other));
        assert_eq!(r.w.interface.quickbars[&other].error(POTION_ABILITY, ""), -1);
        r.w.interface.selected_char = Some(hero);
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, other));
        assert_eq!(
            r.w.interface.quickbars[&other].error(POTION_ABILITY, ""),
            -1,
            "another is selected"
        );
        // Selected, its one-slot bar is a cycle of one.
        r.w.interface.selected_char = Some(other);
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, other));
        assert_eq!(
            r.w.interface.quickbars[&other].error(POTION_ABILITY, ""),
            crate::game::combat::ability::REASON_NO_ITEM
        );
        // No bars: nothing to refresh, nothing made.
        let bare = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        r.w.interface.selected_char = Some(bare);
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, bare));
        assert!(!r.w.interface.quickbars.contains_key(&bare));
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
        r.w.interface.quickbars.insert(hero, bar);
        let cycle = |r: &mut Rig| {
            r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, hero));
            for _ in 0..2 {
                r.with(|f| crate::gui::quickbar::update_quickbar_usable(f, hero));
            }
            let bar = &r.w.interface.quickbars[&hero];
            [
                bar.error(POTION_ABILITY, "potion0"),
                bar.error(POTION_ABILITY, "potion1"),
            ]
        };
        assert_eq!(
            cycle(&mut r),
            [-1, crate::game::combat::ability::REASON_NO_ITEM],
            "only the slot with a resref has an instance to show its reason"
        );
        // The first slot is given its resref, but the bar is not dirty: nothing is rebuilt.
        r.w.interface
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
        assert_eq!(cycle(&mut r)[0], crate::game::combat::ability::REASON_NO_ITEM);
    }

    /// `CCCreature::SetAppearance` (0x006C1400) on a changed appearance removes the projectiles stuck in the creature
    /// (`RemoveProjectilesStuckInTarget` at 0x006C15AA): SetAppearanceType (178) to another row (0x006C1470) lets them go; the
    /// same row changes nothing (0x006C1575).
    #[test]
    fn set_appearance_0x006c1400_lets_the_stuck_projectiles_go_on_a_change() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        r.w.get_mut(c).unwrap().appearance = 5;
        r.call(c, SET_APPEARANCE_TYPE, &[O(c), I(5), I(0)]);
        assert!(!r.w.unstuck.contains(&c), "the same row is no change");
        r.call(c, SET_APPEARANCE_TYPE, &[O(c), I(6), I(0)]);
        assert!(r.w.unstuck.contains(&c));
    }

    /// #444: an ammunition equip in the middle of a staff's draw. `CCCreature::RefreshWieldedWeapons` (0x006A6640), which
    /// `OnItemEquipped` and `OnItemUnequipped` run for the slot, keeps drawn weapons drawn for any slot but the hands
    /// (0x006A6663, 0x006A6667: it raises the events 3 and 4 again) and sheathes both only for a hand's slot or weapons not
    /// drawn (`UpdateWeaponTrees(0, 0)` 0x006A6685, `SetWeaponsDrawn(0, 0)`). So once EquipR has drawn the staff's hand,
    /// its made bolt destroyed and made again (slot 2: the shot's ammunition step, `MakeAmmunition` 0x006A0750 through
    /// `CCCreature::Equip`) leaves the main hand drawn.
    #[test]
    fn refresh_wielded_weapons_0x006a6640_an_ammunition_equip_keeps_a_drawn_hand() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let staff = r.item(STAFF);
        assert!(r.equip(c, staff, 0));
        let bolt = r.slot(c, 2).unwrap();
        // EquipR (event 3) of the draw.
        crate::world::creature::drawn_weapons::equip_animation_event(r.w.get_mut(c).unwrap(), 3);
        assert!(r.unequip(c, bolt), "the made bolt destroyed, slot 2 emptied");
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert_eq!(r.slot(c, 2), None, "nothing is made with RANGEDAMMO empty (0x006A678E)");
        let real = r.item(STAFF_BOLT);
        assert!(r.equip(c, real, 2));
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert!(
            r.slot(c, 2).is_some_and(|b| r.made(b)),
            "a bolt made again once the real one is spent"
        );
        let o = r.w.get(c).unwrap();
        assert!(
            crate::world::creature::drawn_weapons::hand_drawn(o, true),
            "the main hand stays drawn"
        );
        assert!(crate::world::creature::drawn_weapons::weapons_drawn(o));
    }

    /// `CCItem::CanStack` (0x00755CB0) through `ItemLocation::Add` (0x00762240): items alike merge into one stack in the
    /// pack (CreateItemOnObject, 212), and an item already held is not moved again nor merged onto itself (the move's
    /// already-there test, 0x00762A62), so its stack stays as it was.
    #[test]
    fn can_stack_0x00755cb0_merges_alike_items_and_never_an_item_onto_itself() {
        let mut r = Rig::new();
        r.rows.templates.insert(
            "quiver".into(),
            ItemTemplate {
                base_item: ARROWS,
                stack: 5,
                ability: -1,
                ..Default::default()
            },
        );
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let stack = |w: &World, i: u32| w.get(i).unwrap().item.as_ref().unwrap().stack;
        let first = r.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[resource("quiver"), O(c), I(1), text(""), I(0), I(1)],
        );
        let [O(first)] = first[..] else { panic!("{first:?}") };
        let pack_before = r.w.backpack(c).len();
        r.call(
            c,
            CREATE_ITEM_ON_OBJECT,
            &[resource("quiver"), O(c), I(1), text(""), I(0), I(1)],
        );
        assert_eq!(
            r.w.backpack(c).len(),
            pack_before,
            "the second quiver merged onto the first"
        );
        assert_eq!(stack(&r.w, first), 10);
        // The item moved to the pack it is in: nothing happens, no doubling.
        r.with(|f| crate::game::items::loot::acquire_item(f, c, first));
        assert_eq!(stack(&r.w, first), 10);
        assert_eq!(r.w.backpack(c), [first]);
    }

    /// A table with one row: `Layout` 5, `EnableWeaponSets` 0, `AvailableEquipmentSlots` 7.
    struct LayoutRow;

    impl Data for LayoutRow {
        fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
            match column {
                "Layout" => Some(5),
                "EnableWeaponSets" => Some(0),
                "AvailableEquipmentSlots" => Some(7),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            Some("x".into())
        }
        fn ini_value(&self, _: &str, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, _: i32, _: &str) -> Option<i32> {
            Some(1)
        }
        fn m2da_row_id(&self, _: i32, index: i32, _: &str) -> Option<i32> {
            Some(index)
        }
    }

    /// A host with no tables.
    struct NoTables;

    impl Data for NoTables {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ini_value(&self, _: &str, _: &str) -> Option<String> {
            None
        }
    }

    /// `CCCreature::LoadEquipmentLayout` 0x006A3EB0 at 0x006A3FA9: the row-0 row gives the Layout (+0x634), the weapon sets
    /// switch (EnableWeaponSets != 0, +0x644) and the slots (+0xCB0); no table leaves the constructor's values.
    #[test]
    fn load_equipment_layout_0x006a3eb0_reads_layout_and_weapon_sets() {
        let l = crate::game::items::can_use::equipment_layout(&LayoutRow, "anyone");
        assert_eq!((l.layout, l.can_switch_weapon_sets, l.available_slots), (5, false, 7));
        let none = crate::game::items::can_use::equipment_layout(&NoTables, "anyone");
        assert_eq!(
            (none.layout, none.can_switch_weapon_sets, none.available_slots),
            (0, true, -1)
        );
    }

    /// SetItemMaterialType (`ForScript_SetItemMaterialType` 0x00756540) ends by calling its holder's slot 0x28 with the item
    /// (0x007566D8), which for a list location is `ListItemLocation::ReAddItem` (0x007CA770): the item is taken out and added
    /// again, and `FindLocationFor` (0x007CA5E0) places one that does not stack beside the first item it `CanMergeWith`
    /// (0x00755A70: the material among what must be alike), so a changed material moves it there. An item in the list
    /// that nothing merges with stays at the end, and an item whose holder is a wearer's slot is left where it is.
    #[test]
    fn set_item_material_type_0x00756540_re_adds_the_item_to_its_list_location() {
        let mut r = Rig::new();
        let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, Vec3::ZERO);
        let [a, b, c] = [(SWORD, 1), (SWORD, 2), (SWORD, 1)].map(|(base, material)| {
            let item = r.item(base);
            let data = r.w.get_mut(item).unwrap().item.as_mut().unwrap();
            data.material = material;
            data.owner = chest;
            r.w.get_mut(chest).unwrap().inventory.push(item);
            item
        });
        // B takes A's material: removed and added again, it goes beside A, the first it merges with.
        r.call(chest, SET_ITEM_MATERIAL_TYPE, &[O(b), I(1)]);
        assert_eq!(r.w.get(chest).unwrap().inventory, [b, a, c]);
        // Given a material nothing has, it goes to the end.
        r.call(chest, SET_ITEM_MATERIAL_TYPE, &[O(b), I(3)]);
        assert_eq!(r.w.get(chest).unwrap().inventory, [a, c, b]);
        // It is the same item still, in the same holder, and the re-add raised no event.
        assert_eq!(r.w.get(b).unwrap().item.as_ref().unwrap().owner, chest);
        assert!(events(&mut r.w).is_empty());
    }

    /// `CCItem::RemoveProperty` (0x007562E0) ends by telling the item's holder through its slot 0x28 (CALL at 0x007563AE), as
    /// AddProperty does: for a list location `ListItemLocation::ReAddItem` (0x007CA770) takes the item out and adds it again, so one
    /// whose property lists now equal an entry's goes beside it (`CanMergeWith` 0x00755A70 compares them).
    #[test]
    fn remove_property_0x007562e0_re_adds_the_item_to_its_list_location() {
        /// Fixture: a property id the middle sword alone has.
        const PROPERTY: i32 = 1003;
        /// Fixture: its power.
        const POWER: i32 = 2;
        let mut r = Rig::new();
        let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, Vec3::ZERO);
        let [a, b, c] = [SWORD; 3].map(|base| {
            let item = r.item(base);
            r.w.get_mut(item).unwrap().item.as_mut().unwrap().owner = chest;
            r.w.get_mut(chest).unwrap().inventory.push(item);
            item
        });
        {
            let props = &mut r.w.get_mut(b).unwrap().item.as_mut().unwrap().props;
            props.properties.push(PROPERTY);
            props.powers.push(POWER);
            props.property_effects.push(-1);
        }
        r.call(chest, REMOVE_ITEM_PROPERTY, &[O(b), I(PROPERTY)]);
        assert_eq!(r.w.get(chest).unwrap().inventory, [b, a, c]);
    }

    fn irremovable(r: &Rig, item: u32) -> bool {
        r.w.get(item).unwrap().item.as_ref().unwrap().irremovable
    }

    /// `ForScript_SetItemIrremovable` (0x00752BF0) sets the item's attribute (+0x630, its setter slot +0x54 at 0x00752C07) to the
    /// value given: on, then off again.
    #[test]
    fn set_item_irremovable_0x00752bf0_sets_the_attribute_on_and_off() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(!irremovable(&r, sword));
        r.call(c, SET_ITEM_IRREMOVABLE, &[O(sword), I(1)]);
        assert!(irremovable(&r, sword));
        r.call(c, SET_ITEM_IRREMOVABLE, &[O(sword), I(0)]);
        assert!(!irremovable(&r, sword));
    }

    /// 0x00752C1E: a worn item's holder is an equipment slot, whose slot 0x28 is a bare `ret` (0x00455850): the attribute is set
    /// and the item stays in its slot, not re-added to any backpack.
    #[test]
    fn set_item_irremovable_0x00752bf0_leaves_a_worn_item_in_its_slot() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 0));
        r.call(c, SET_ITEM_IRREMOVABLE, &[O(sword), I(1)]);
        assert!(irremovable(&r, sword));
        assert_eq!(r.slot(c, 0), Some(sword));
        assert!(!r.w.backpack(c).contains(&sword));
    }

    /// 0x00752C10: an item with no holder (+0x4E8 null) has its attribute set and nothing more: no holder takes it, no event.
    #[test]
    fn set_item_irremovable_0x00752bf0_sets_an_item_with_no_holder_alone() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        events(&mut r.w);
        r.call(c, SET_ITEM_IRREMOVABLE, &[O(sword), I(1)]);
        assert!(irremovable(&r, sword));
        assert_eq!(r.w.get(sword).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(events(&mut r.w).is_empty());
    }

    /// SetItemIrremovable's handler (0x006654B0) passes `value != 0` (`CMP / SETNZ` at 0x006654F8): any nonzero value, negative
    /// ones too, sets the flag.
    #[test]
    fn set_item_irremovable_0x006654b0_takes_any_nonzero_value_as_true() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        for v in [5, -1] {
            r.call(c, SET_ITEM_IRREMOVABLE, &[O(sword), I(0)]);
            assert!(!irremovable(&r, sword));
            r.call(c, SET_ITEM_IRREMOVABLE, &[O(sword), I(v)]);
            assert!(irremovable(&r, sword), "value {v}");
        }
    }

    /// 0x006654F6: an object that is no item (`GetItemById` 0x005D5870 gives null) is passed over, and the handler returns 0
    /// (0x00665508) with nothing pushed: a creature given keeps its state, OBJECT_INVALID is no error.
    #[test]
    fn set_item_irremovable_0x006654b0_passes_over_an_object_that_is_no_item() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.call(c, SET_ITEM_IRREMOVABLE, &[O(c), I(1)]).is_empty());
        assert!(r.w.get(c).unwrap().item.is_none());
        assert!(r.call(c, SET_ITEM_IRREMOVABLE, &[O(OBJECT_INVALID), I(1)]).is_empty());
        assert!(!irremovable(&r, sword));
    }

    /// The handler pushes nothing for an item either (0x00665508 returns 0, no push).
    #[test]
    fn set_item_irremovable_0x006654b0_pushes_no_value() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.call(c, SET_ITEM_IRREMOVABLE, &[O(sword), I(1)]).is_empty());
    }

    /// SetItemIrremovable (`ForScript_SetItemIrremovable` 0x00752BF0), SetItemIndestructible (0x00752C30) and SetItemAbilityId
    /// (0x00752D80) each end by calling the item's holder's slot 0x28 with it (the `CALL EAX` at 0x00752C1E, 0x00752C5E and 0x00752DAE):
    /// `ListItemLocation::ReAddItem` (0x007CA770) for a list location, which takes the item out and adds it again, so one whose
    /// attribute now equals an entry's goes beside it (`CanMergeWith` 0x00755A70 compares all three).
    #[test]
    fn item_attribute_setters_0x00752bf0_0x00752c30_0x00752d80_re_add_the_item_to_its_list_location() {
        for (command, set) in [
            (SET_ITEM_IRREMOVABLE, 0),
            (SET_ITEM_INDESTRUCTIBLE, 0),
            (SET_ITEM_ABILITY_ID, 0), // the value is the others' own, read below
        ] {
            let mut r = Rig::new();
            let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, Vec3::ZERO);
            let [a, b, c] = [SWORD; 3].map(|base| {
                let item = r.item(base);
                r.w.get_mut(item).unwrap().item.as_mut().unwrap().owner = chest;
                r.w.get_mut(chest).unwrap().inventory.push(item);
                item
            });
            // B differs from the others in the attribute, so it stays where it is until the setter makes it alike.
            {
                let data = r.w.get_mut(b).unwrap().item.as_mut().unwrap();
                match command {
                    SET_ITEM_IRREMOVABLE => data.irremovable = true,
                    SET_ITEM_INDESTRUCTIBLE => data.indestructible = true,
                    _ => data.ability = 9,
                }
            }
            // The value that makes B alike is the others' own: for the ability, what the template load gives an item whose
            // template has none, `INVALID_ITEM_ABILITY` (a negative AbilityID read as 200000, 0x007575ED-0x007575EF).
            let set = if command == SET_ITEM_ABILITY_ID {
                r.w.get(a).unwrap().item.as_ref().unwrap().ability
            } else {
                set
            };
            // SetItemAbilityId takes nPower too (script.ldf), which its handler leaves on the stack.
            let args = [O(b), I(set), I(0)];
            r.call(
                chest,
                command,
                &args[..if command == SET_ITEM_ABILITY_ID { 3 } else { 2 }],
            );
            assert_eq!(r.w.get(chest).unwrap().inventory, [b, a, c], "command {command}");
            assert!(events(&mut r.w).is_empty(), "the re-add raised no event");
        }
    }

    /// `ForScript_SetItemIndestructible` (0x00752C30) stores the flag (the +0x640 object's slot 0x54, 0x00752C47) that
    /// IsItemIndestructible (0x0066BDE0) reads back; the handler (0x00665510) passes `value != 0` (SETNZ at 0x0066555D), so any
    /// nonzero value reads 1.
    #[test]
    fn set_item_indestructible_0x00752c30_stores_the_flag_is_item_indestructible_reads() {
        use crate::scripting::commands::names::IS_ITEM_INDESTRUCTIBLE;
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert_eq!(r.call(c, IS_ITEM_INDESTRUCTIBLE, &[O(sword)]), [I(0)]);
        r.call(c, SET_ITEM_INDESTRUCTIBLE, &[O(sword), I(1)]);
        assert_eq!(r.call(c, IS_ITEM_INDESTRUCTIBLE, &[O(sword)]), [I(1)]);
        r.call(c, SET_ITEM_INDESTRUCTIBLE, &[O(sword), I(0)]);
        assert_eq!(r.call(c, IS_ITEM_INDESTRUCTIBLE, &[O(sword)]), [I(0)]);
        r.call(c, SET_ITEM_INDESTRUCTIBLE, &[O(sword), I(7)]);
        assert_eq!(r.call(c, IS_ITEM_INDESTRUCTIBLE, &[O(sword)]), [I(1)]);
    }

    /// 0x00752C5E: the holder's slot 0x28 with the item, for a list location `ListItemLocation::ReAddItem` (0x007CA770): the
    /// item is taken out and added again, before the first entry it now merges with (`CanMergeWith` 0x00755A70 compares the
    /// flag), with no event raised.
    #[test]
    fn set_item_indestructible_0x00752c30_re_adds_the_item_beside_its_new_match() {
        let mut r = Rig::new();
        let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, Vec3::ZERO);
        let [a, b, c] = [SWORD; 3].map(|base| {
            let item = r.item(base);
            r.w.get_mut(item).unwrap().item.as_mut().unwrap().owner = chest;
            r.w.get_mut(chest).unwrap().inventory.push(item);
            item
        });
        r.w.get_mut(c).unwrap().item.as_mut().unwrap().indestructible = true;
        events(&mut r.w);
        r.call(chest, SET_ITEM_INDESTRUCTIBLE, &[O(a), I(1)]);
        assert_eq!(r.w.get(chest).unwrap().inventory, [b, a, c]);
        assert!(r.w.get(a).unwrap().item.as_ref().unwrap().indestructible);
        assert!(events(&mut r.w).is_empty());
    }

    /// 0x00752C50: an item with no holder (+0x4E8 null) has the flag set and nothing more; a worn one's holder is an equipment
    /// slot, whose slot 0x28 is a bare `ret` (0x00455850): it stays in its slot, not put in any backpack.
    #[test]
    fn set_item_indestructible_0x00752c30_sets_an_unheld_or_worn_item_in_place() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let loose = r.item(SWORD);
        events(&mut r.w);
        r.call(c, SET_ITEM_INDESTRUCTIBLE, &[O(loose), I(1)]);
        assert!(r.w.get(loose).unwrap().item.as_ref().unwrap().indestructible);
        assert_eq!(r.w.get(loose).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(events(&mut r.w).is_empty());

        let worn = r.item(SWORD);
        assert!(r.equip(c, worn, 0));
        r.call(c, SET_ITEM_INDESTRUCTIBLE, &[O(worn), I(1)]);
        assert!(r.w.get(worn).unwrap().item.as_ref().unwrap().indestructible);
        assert_eq!(r.slot(c, 0), Some(worn));
        assert!(!r.w.backpack(c).contains(&worn));
    }

    /// SETITEMINDESTRUCTIBLE (0x00665510) pops the item (0x0066551D) and the int (0x0066553C) and pushes nothing (0x00665568);
    /// a negative value is nonzero to the SETNZ at 0x0066555D, so it sets the flag.
    #[test]
    fn set_item_indestructible_0x00665510_pops_both_pushes_nothing_and_takes_a_negative_as_set() {
        use crate::scripting::commands::names::IS_ITEM_INDESTRUCTIBLE;
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.call(c, SET_ITEM_INDESTRUCTIBLE, &[O(sword), I(-1)]).is_empty());
        assert_eq!(r.call(c, IS_ITEM_INDESTRUCTIBLE, &[O(sword)]), [I(1)]);
    }

    /// 0x00665556: an object that is no item (GetItemById 0x005D5870 null: a creature, OBJECT_INVALID) skips the setter, so no
    /// item's flag changes and no event is raised.
    #[test]
    fn set_item_indestructible_0x00665510_does_nothing_for_an_object_that_is_no_item() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        events(&mut r.w);
        assert!(r.call(c, SET_ITEM_INDESTRUCTIBLE, &[O(c), I(1)]).is_empty());
        assert!(
            r.call(c, SET_ITEM_INDESTRUCTIBLE, &[O(OBJECT_INVALID), I(1)])
                .is_empty()
        );
        assert!(r.w.get(c).unwrap().item.is_none());
        assert!(!r.w.get(sword).unwrap().item.as_ref().unwrap().indestructible);
        assert!(events(&mut r.w).is_empty());
    }

    /// ISITEMINDESTRUCTIBLE (0x0066BDE0) pops the object (0x0066BDEF) and pushes one int (0x0066BE2B): the byte of the item's own
    /// +0x640 attribute (0x0066BE21), so of two items only the one made indestructible reads 1.
    #[test]
    fn is_item_indestructible_0x0066bde0_pushes_one_int_the_items_own_flag() {
        use crate::scripting::commands::names::IS_ITEM_INDESTRUCTIBLE;
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let [a, b] = [SWORD; 2].map(|base| r.item(base));
        r.w.get_mut(b).unwrap().item.as_mut().unwrap().indestructible = true;
        assert_eq!(r.call(c, IS_ITEM_INDESTRUCTIBLE, &[O(a)]), [I(0)]);
        assert_eq!(r.call(c, IS_ITEM_INDESTRUCTIBLE, &[O(b)]), [I(1)]);
    }

    /// 0x0066BE14: an object that is no item (GetItemById 0x005D5870 null) reads the 0 ESI starts at (0x0066BDED).
    #[test]
    fn is_item_indestructible_0x0066bde0_answers_0_for_an_object_that_is_no_item() {
        use crate::scripting::commands::names::IS_ITEM_INDESTRUCTIBLE;
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        assert_eq!(r.call(c, IS_ITEM_INDESTRUCTIBLE, &[O(c)]), [I(0)]);
        assert_eq!(r.call(c, IS_ITEM_INDESTRUCTIBLE, &[O(OBJECT_INVALID)]), [I(0)]);
    }

    /// The hash a table's column is found by: the CRC-32 (`Crc32Wide` 0x004CA9A0) of its name with A to Z lowered
    /// (`String::ToLowerAscii` 0x004C3970), as `CCItem::GetStatColumnHash` (0x007530A0) makes it of a label.
    fn column_hash(name: &str) -> u32 {
        let lowered: Vec<u16> = name.to_ascii_lowercase().encode_utf16().collect();
        crate::world::pool::crc_32_wide(&lowered)
    }

    /// Tables whose cells are found by their column's hash, as the install's are (`dl_worksheet_cell` hashes the name it is
    /// given): `(table, row, column, value)`.
    #[derive(Default)]
    struct StatTables {
        strings: Vec<(i32, i32, &'static str, &'static str)>,
        ints: Vec<(i32, i32, &'static str, i32)>,
        floats: Vec<(i32, i32, &'static str, f32)>,
    }

    impl Data for StatTables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            let h = column_hash(column);
            self.ints
                .iter()
                .find(|c| c.0 == table && c.1 == row && column_hash(c.2) == h)
                .map(|c| c.3)
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            let h = column_hash(column);
            self.floats
                .iter()
                .find(|c| c.0 == table && c.1 == row && column_hash(c.2) == h)
                .map(|c| c.3)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            let h = column_hash(column);
            self.strings
                .iter()
                .find(|c| c.0 == table && c.1 == row && column_hash(c.2) == h)
                .map(|c| c.3.to_owned())
        }
    }

    /// Fixture: a base item's row.
    const BASE: i32 = 5;

    /// `CCItem::GetStatColumnHash` (0x007530A0): the stat's column is the one its itemstatdefines row labels (the Label cell,
    /// hash 0xB49CA166, at 0x0075310D), and GetItemStat reads the base item's itemstats cell in it, not a neighbour's.
    #[test]
    fn get_stat_column_hash_0x007530a0_names_the_column_the_label_gives() {
        let tables = StatTables {
            strings: vec![
                (super::ITEM_STAT_DEFINES, 3, "Label", "attack"),
                (super::ITEM_STAT_DEFINES, 4, "Label", "defense"),
            ],
            floats: vec![
                (super::ITEM_STATS, BASE, "attack", 12.0),
                (super::ITEM_STATS, BASE, "defense", 99.0),
            ],
            ..Default::default()
        };
        assert_eq!(super::stat_of(&tables, BASE, 0, 3), 12.0);
        assert_eq!(super::stat_of(&tables, BASE, 0, 4), 99.0);
        // The Label column the exe asks for is the column named "Label" hashed lowercased.
        assert_eq!(column_hash("Label"), crate::gui::views::RACE_LABEL_HASH);
    }

    /// 0x00753118: the label is lowered (ASCII) before its CRC is taken, so a label in mixed case names the same column as
    /// its lowercase spelling.
    #[test]
    fn get_stat_column_hash_0x007530a0_lowers_the_label_before_hashing() {
        assert_eq!(column_hash("AttackBonus"), column_hash("attackbonus"));
        let tables = StatTables {
            strings: vec![(super::ITEM_STAT_DEFINES, 3, "Label", "AttackBonus")],
            floats: vec![(super::ITEM_STATS, BASE, "attackbonus", 7.0)],
            ..Default::default()
        };
        assert_eq!(super::stat_of(&tables, BASE, 0, 3), 7.0);
    }

    /// `ForScript_GetItemStat` (0x00753CE0) reads materialrules (0x9F) at the material's row in the same column hash: the
    /// stat's own factor multiplies it, not another stat's.
    #[test]
    fn get_stat_column_hash_0x007530a0_is_the_material_rules_column_too() {
        let tables = StatTables {
            strings: vec![(super::ITEM_STAT_DEFINES, 3, "Label", "attack")],
            ints: vec![(super::MATERIAL_TYPES, 2, "Material", 4)],
            floats: vec![
                (super::ITEM_STATS, BASE, "attack", 12.0),
                (super::MATERIAL_RULES, 4, "attack", 1.5),
                (super::MATERIAL_RULES, 4, "defense", 3.0),
            ],
        };
        assert_eq!(super::stat_of(&tables, BASE, 2, 3), 18.0);
    }

    /// A stat itemstatdefines has no Label for gives the hash of an empty string, a column no table has (and a missing table
    /// 0, 0x007530E0-0x007530E4): GetItemStat reads nothing and answers its 0.0 start (FLDZ at 0x00753CEF).
    #[test]
    fn get_stat_column_hash_0x007530a0_without_a_label_reads_nothing() {
        let tables = StatTables {
            strings: vec![(super::ITEM_STAT_DEFINES, 3, "Label", "attack")],
            floats: vec![(super::ITEM_STATS, BASE, "attack", 12.0)],
            ..Default::default()
        };
        assert_eq!(super::stat_of(&tables, BASE, 0, 8), 0.0);
        assert_eq!(super::stat_of(&StatTables::default(), BASE, 0, 3), 0.0);
    }

    /// `ForScript_GetItemStat` (0x00753CE0): a stat with a Label whose itemstats cell the base item lacks keeps the 0.0 start
    /// (FLDZ at 0x00753CEF), whatever the material's factor.
    #[test]
    fn for_script_get_item_stat_0x00753ce0_without_an_item_stats_cell_answers_0() {
        let tables = StatTables {
            strings: vec![(super::ITEM_STAT_DEFINES, 3, "Label", "attack")],
            ints: vec![(super::MATERIAL_TYPES, 2, "Material", 4)],
            floats: vec![
                (super::ITEM_STATS, BASE + 1, "attack", 12.0),
                (super::MATERIAL_RULES, 4, "attack", 1.5),
            ],
        };
        assert_eq!(super::stat_of(&tables, BASE, 2, 3), 0.0);
    }

    /// 0x00753D33: a material of 0 (materialtypes' Material 0, or no materialtypes row) jumps past the materialrules lookup
    /// to 0x00753D5B, so the factor stays the FLD1 of 0x00753D22 whatever materialrules' row 0 holds.
    #[test]
    fn for_script_get_item_stat_0x00753ce0_material_0_skips_materialrules_row_0() {
        let tables = StatTables {
            strings: vec![(super::ITEM_STAT_DEFINES, 3, "Label", "attack")],
            ints: vec![(super::MATERIAL_TYPES, 2, "Material", 0)],
            floats: vec![
                (super::ITEM_STATS, BASE, "attack", 12.0),
                (super::MATERIAL_RULES, 0, "attack", 3.0),
            ],
        };
        assert_eq!(super::stat_of(&tables, BASE, 2, 3), 12.0);
        assert_eq!(super::stat_of(&tables, BASE, 9, 3), 12.0);
    }

    /// 0x00753D5E-0x00753D6C: a materialrules factor at or below 0 is made 1; a positive one, below 1 too, multiplies.
    #[test]
    fn for_script_get_item_stat_0x00753ce0_a_non_positive_factor_is_1() {
        for (factor, want) in [(0.0, 12.0), (-2.0, 12.0), (0.5, 6.0), (2.0, 24.0)] {
            let tables = StatTables {
                strings: vec![(super::ITEM_STAT_DEFINES, 3, "Label", "attack")],
                ints: vec![(super::MATERIAL_TYPES, 2, "Material", 4)],
                floats: vec![
                    (super::ITEM_STATS, BASE, "attack", 12.0),
                    (super::MATERIAL_RULES, 4, "attack", factor),
                ],
            };
            assert_eq!(super::stat_of(&tables, BASE, 2, 3), want, "factor {factor}");
        }
    }

    /// 0x00753D59: a materialrules cell the material's row lacks leaves the factor at its 1 (0x00753D22).
    #[test]
    fn for_script_get_item_stat_0x00753ce0_a_missing_factor_is_1() {
        let tables = StatTables {
            strings: vec![(super::ITEM_STAT_DEFINES, 3, "Label", "attack")],
            ints: vec![(super::MATERIAL_TYPES, 2, "Material", 4)],
            floats: vec![
                (super::ITEM_STATS, BASE, "attack", 12.0),
                (super::MATERIAL_RULES, 5, "attack", 3.0),
            ],
        };
        assert_eq!(super::stat_of(&tables, BASE, 2, 3), 12.0);
    }

    fn ability(r: &Rig, item: u32) -> i32 {
        r.w.get(item).unwrap().item.as_ref().unwrap().ability
    }

    /// `ForScript_SetItemAbilityId` (0x00752D80) stores the int as it is given (the +0x660 attribute's slot 0x54 at
    /// 0x00752D97; the handler passes the popped int unchanged, 0x0065E388): GetItemAbilityId reads back that value, 0 and a
    /// negative one included.
    #[test]
    fn set_item_ability_id_0x00752d80_stores_the_value_as_given() {
        use crate::scripting::commands::names::GET_ITEM_ABILITY_ID;
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        for value in [300, 0, -5] {
            r.call(c, SET_ITEM_ABILITY_ID, &[O(sword), I(value), I(1)]);
            assert_eq!(r.call(c, GET_ITEM_ABILITY_ID, &[O(sword)]), [I(value)]);
        }
    }

    /// 0x00752DAE: the holder's slot 0x28, `ListItemLocation::ReAddItem` (0x007CA770) for a chest: the item goes out and back
    /// in, just before the first entry it now merges with (`CanMergeWith` 0x00755A70 compares the ability), with no event.
    #[test]
    fn set_item_ability_id_0x00752d80_re_adds_the_item_beside_its_new_match() {
        let mut r = Rig::new();
        let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, Vec3::ZERO);
        let [a, b, c] = [SWORD; 3].map(|base| {
            let item = r.item(base);
            r.w.get_mut(item).unwrap().item.as_mut().unwrap().owner = chest;
            r.w.get_mut(chest).unwrap().inventory.push(item);
            item
        });
        r.w.get_mut(c).unwrap().item.as_mut().unwrap().ability = 7;
        events(&mut r.w);
        r.call(chest, SET_ITEM_ABILITY_ID, &[O(a), I(7), I(0)]);
        assert_eq!(ability(&r, a), 7);
        assert_eq!(r.w.get(chest).unwrap().inventory, [b, a, c]);
        assert!(events(&mut r.w).is_empty());
    }

    /// 0x00752DA0: an item with no holder (+0x4E8 null) takes the ability and nothing more; a worn one's holder is an
    /// equipment slot, whose slot 0x28 is a bare `ret` (0x00455850): it keeps its slot.
    #[test]
    fn set_item_ability_id_0x00752d80_sets_an_unheld_or_worn_item_in_place() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let loose = r.item(SWORD);
        events(&mut r.w);
        r.call(c, SET_ITEM_ABILITY_ID, &[O(loose), I(4), I(0)]);
        assert_eq!(ability(&r, loose), 4);
        assert_eq!(r.w.get(loose).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(events(&mut r.w).is_empty());

        let worn = r.item(SWORD);
        assert!(r.equip(c, worn, 0));
        r.call(c, SET_ITEM_ABILITY_ID, &[O(worn), I(4), I(0)]);
        assert_eq!(ability(&r, worn), 4);
        assert_eq!(r.slot(c, 0), Some(worn));
        assert!(!r.w.backpack(c).contains(&worn));
    }

    /// SETITEMABILITYID (0x0065E330) pops the item (0x0065E34D) and nAbilityId (0x0065E36C) alone: nPower stays on the stack.
    #[test]
    fn set_item_ability_id_0x0065e330_leaves_npower_on_the_stack() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert_eq!(r.call(c, SET_ITEM_ABILITY_ID, &[O(sword), I(3), I(8)]), [I(8)]);
        assert_eq!(ability(&r, sword), 3);
    }

    /// 0x0065E386: an object that is no item (GetItemById 0x005D5870 null: a creature, OBJECT_INVALID) skips the setter;
    /// the handler pushes nothing either way (0x0065E394), so only the unpopped nPower is left, and no item changes.
    #[test]
    fn set_item_ability_id_0x0065e330_does_nothing_for_an_object_that_is_no_item() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        let before = ability(&r, sword);
        events(&mut r.w);
        assert_eq!(r.call(c, SET_ITEM_ABILITY_ID, &[O(c), I(3), I(8)]), [I(8)]);
        assert_eq!(r.call(c, SET_ITEM_ABILITY_ID, &[O(OBJECT_INVALID), I(3), I(8)]), [I(8)]);
        assert!(r.w.get(c).unwrap().item.is_none());
        assert_eq!(ability(&r, sword), before);
        assert!(events(&mut r.w).is_empty());
    }

    /// 0x00752DB7: the last call, the item's vtable +0x64, is `Stub::NoOp` 0x005BDCF0 for an item: a worn item's new ability
    /// is not granted to its wearer, which gains no effect and hears no event; the item keeps its slot.
    #[test]
    fn set_item_ability_id_0x00752d80_grants_a_worn_items_ability_to_no_one() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let worn = r.item(SWORD);
        assert!(r.equip(c, worn, 0));
        let effects = r.w.get(c).unwrap().effects.len();
        events(&mut r.w);
        r.call(c, SET_ITEM_ABILITY_ID, &[O(worn), I(4), I(0)]);
        assert_eq!(ability(&r, worn), 4);
        assert_eq!(r.w.get(c).unwrap().effects.len(), effects);
        assert!(events(&mut r.w).is_empty());
        assert_eq!(r.slot(c, 0), Some(worn));
    }

    fn damaged(r: &Rig, item: u32) -> bool {
        r.w.get(item).unwrap().item.as_ref().unwrap().damaged
    }

    /// `CCItem::HandleMessage_RepairItemMessage` (0x00752CD0) sets the Damaged attribute (+0x5E0) to 0 through its setter,
    /// slot 0x54 with 0 (0x00752D3F-0x00752D41): a damaged item is mended, and an undamaged one stays undamaged.
    #[test]
    fn handle_message_repair_item_message_0x00752cd0_clears_damaged() {
        let mut r = Rig::new();
        let sword = r.item(SWORD);
        r.w.get_mut(sword).unwrap().item.as_mut().unwrap().damaged = true;
        r.with(|f| super::repair_item_gui(f, sword));
        assert!(!damaged(&r, sword));
        r.with(|f| super::repair_item_gui(f, sword));
        assert!(!damaged(&r, sword));
    }

    /// 0x00752D41 calls the attribute's own setter, not `CCItem::SetDamaged` (0x00753250, which tells the holder): the item's
    /// list location is not told, so a mended item stays where it is in the chest though it now merges with the first entry.
    #[test]
    fn handle_message_repair_item_message_0x00752cd0_leaves_the_item_in_place() {
        let mut r = Rig::new();
        let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, Vec3::ZERO);
        let [a, b, c] = [SWORD; 3].map(|base| {
            let item = r.item(base);
            r.w.get_mut(item).unwrap().item.as_mut().unwrap().owner = chest;
            r.w.get_mut(chest).unwrap().inventory.push(item);
            item
        });
        r.w.get_mut(b).unwrap().item.as_mut().unwrap().damaged = true;
        events(&mut r.w);
        r.with(|f| super::repair_item_gui(f, b));
        assert!(!damaged(&r, b));
        assert_eq!(r.w.get(chest).unwrap().inventory, [a, b, c]);
        assert!(events(&mut r.w).is_empty());
    }

    /// 0x00752D1A: `PlayGUISound(0x4D, "Click")`, the row `REPAIR_SOUND_ROW`, played whether or not the item was damaged.
    #[test]
    fn handle_message_repair_item_message_0x00752cd0_plays_the_repair_row() {
        let mut r = Rig::new();
        let sword = r.item(SWORD);
        let moved = r.with(|f| super::repair_item_gui(f, sword));
        assert_eq!(moved.sound_row, Some(super::REPAIR_SOUND_ROW));
        r.w.get_mut(sword).unwrap().item.as_mut().unwrap().damaged = true;
        let moved = r.with(|f| super::repair_item_gui(f, sword));
        assert_eq!(moved.sound_row, Some(super::REPAIR_SOUND_ROW));
    }

    /// 0x00752D43: `MOV AL,1`, the message handled; nothing about it is a full backpack.
    #[test]
    fn handle_message_repair_item_message_0x00752cd0_answers_handled() {
        let mut r = Rig::new();
        let sword = r.item(SWORD);
        r.w.get_mut(sword).unwrap().item.as_mut().unwrap().damaged = true;
        let moved = r.with(|f| super::repair_item_gui(f, sword));
        assert!(moved.done);
        assert!(!moved.flash_full);
    }

    /// `ListItemLocation::FindLocationFor` (0x007CA5E0), the one search `ItemLocation::Add` (0x00762240) places an arriving item
    /// by: one that does not stack goes just before the first entry it `CanMergeWith` (0x00755A70), not at the end.
    #[test]
    fn find_location_for_0x007ca5e0_places_an_arriving_item_before_the_entry_it_merges_with() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let [a, b, new] = [(SWORD, 1), (SWORD, 2), (SWORD, 2)].map(|(base, material)| {
            let item = r.item(base);
            r.w.get_mut(item).unwrap().item.as_mut().unwrap().material = material;
            item
        });
        r.with(|f| crate::game::items::loot::acquire_item(f, c, a));
        r.with(|f| crate::game::items::loot::acquire_item(f, c, b));
        r.with(|f| crate::game::items::loot::acquire_item(f, c, new));
        assert_eq!(r.w.backpack(c), [a, new, b], "beside the alike item, not at the end");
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

    /// An item's stack, `None` once it is gone.
    fn stack_of(w: &World, i: u32) -> Option<i32> {
        w.get(i).and_then(|o| o.item.as_ref()).map(|i| i.stack)
    }

    /// `SetItemStackSize` (0x0066A8A0, command 301): a size equal to the item's own does nothing
    /// (`0066a94b CMP size,[+0x5F0] / JZ`), so an item already at 0 asked for 0 or less is not destroyed.
    #[test]
    fn set_item_stack_size_0x0066a8a0_does_nothing_for_the_same_size() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let empty = r.item(ARROWS);
        r.w.get_mut(empty).unwrap().item.as_mut().unwrap().stack = 0;
        r.call(c, SET_ITEM_STACK_SIZE, &[O(empty), I(0)]);
        assert_eq!(
            stack_of(&r.w, empty),
            Some(0),
            "0066a94b: the same size leaves the item alone"
        );
        r.call(c, SET_ITEM_STACK_SIZE, &[O(empty), I(-3)]);
        assert_eq!(stack_of(&r.w, empty), Some(0), "0066a91e: -3 clamps to 0, its own size");

        let full = r.item(ARROWS);
        r.w.get_mut(full).unwrap().item.as_mut().unwrap().stack = 99;
        r.call(c, SET_ITEM_STACK_SIZE, &[O(full), I(500)]);
        assert_eq!(stack_of(&r.w, full), Some(99));
    }

    /// `SetItemStackSize` (0x0066A8A0): an item that does not stack (`IsStackable` 0x00753C60 false at 0x0066A8FD: StackSize
    /// 1, or made ammunition) and an object that is not an item (`GetItemById` null, 0x0066A8F2) are left as they are, even
    /// asked for 0.
    #[test]
    fn set_item_stack_size_0x0066a8a0_leaves_what_does_not_stack() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        r.call(c, SET_ITEM_STACK_SIZE, &[O(sword), I(5)]);
        assert_eq!(stack_of(&r.w, sword), Some(1));
        r.call(c, SET_ITEM_STACK_SIZE, &[O(sword), I(0)]);
        assert_eq!(stack_of(&r.w, sword), Some(1), "0066a8fd: not stackable, not destroyed");

        let made = r.item(ARROWS);
        r.w.get_mut(made).unwrap().item.as_mut().unwrap().made = true;
        r.call(c, SET_ITEM_STACK_SIZE, &[O(made), I(0)]);
        assert_eq!(stack_of(&r.w, made), Some(1), "made ammunition does not stack");

        r.call(c, SET_ITEM_STACK_SIZE, &[O(c), I(0)]);
        assert!(r.w.get(c).is_some(), "0066a8f2: not an item, nothing done");
    }

    /// `SetItemStackSize` (0x0066A8A0): a size above StackSize is stored as StackSize (0x0066A90C-0x0066A938).
    #[test]
    fn set_item_stack_size_0x0066a8a0_clamps_to_stack_size() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let arrows = r.item(ARROWS);
        r.call(c, SET_ITEM_STACK_SIZE, &[O(arrows), I(500)]);
        assert_eq!(stack_of(&r.w, arrows), Some(99), "0066a90c: at most StackSize");
        let exact = r.item(ARROWS);
        r.call(c, SET_ITEM_STACK_SIZE, &[O(exact), I(99)]);
        assert_eq!(stack_of(&r.w, exact), Some(99));
    }

    /// `SetItemStackSize` (0x0066A8A0): a size from 1 to StackSize is stored as given and the item kept (0x0066A92F,
    /// 0x0066A95F `JG`).
    #[test]
    fn set_item_stack_size_0x0066a8a0_stores_a_size_in_range() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let arrows = r.item(ARROWS);
        r.call(c, SET_ITEM_STACK_SIZE, &[O(arrows), I(40)]);
        assert_eq!(stack_of(&r.w, arrows), Some(40));
        r.call(c, SET_ITEM_STACK_SIZE, &[O(arrows), I(1)]);
        assert_eq!(
            stack_of(&r.w, arrows),
            Some(1),
            "0066a95f: 1 is above 0, the item stays"
        );
    }

    /// `SetItemStackSize` (0x0066A8A0): a size of 0 or less, unlike the item's own, is stored as 0 and the item's slot
    /// 0x198 is called with 0 (PUSH 0x0 at 0x0066A969, CALL at 0x0066A96D: `CCItem::ForScript_DestroyObject` 0x00752C90):
    /// out of its holder at once, its destroy event queued, and gone only when that event is delivered. The test at
    /// 0x0066A95A reads the clamped size, so -4 destroys as 0 does.
    #[test]
    fn set_item_stack_size_0x0066a8a0_destroys_at_zero_or_less() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let loose = r.item(ARROWS);
        r.call(c, SET_ITEM_STACK_SIZE, &[O(loose), I(0)]);
        assert!(r.w.get(loose).unwrap().destroy_pending, "0066a96d: its destroy asked");

        let held = r.item(ARROWS);
        r.w.get_mut(held).unwrap().item.as_mut().unwrap().owner = c;
        r.w.get_mut(c).unwrap().inventory.push(held);
        r.call(c, SET_ITEM_STACK_SIZE, &[O(held), I(-4)]);
        let x = r.w.get(held).expect("still there until its event");
        assert!(x.destroy_pending, "0066a95a: a clamped size of 0 asks its destroy");
        assert_eq!(x.item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(
            !r.w.get(c).unwrap().inventory.contains(&held),
            "00752ca7: taken out of its holder at once"
        );
        r.w.destroy_due();
        assert!(r.w.get(loose).is_none(), "the event 0xB destroys it");
        assert!(r.w.get(held).is_none(), "the event 0xB destroys it");
    }

    /// `SetItemStackSize` (0x0066A8A0) into `CCItem::ForScript_DestroyObject` (0x00752C90): an item not destroyable leaves its
    /// holder at once (0x00752CA7) but its event 0xB destroys nothing (`CCObject::EventHandler` 0x00698A50 tests +0x2BC).
    #[test]
    fn set_item_stack_size_0x0066a8a0_takes_out_but_keeps_an_item_not_destroyable() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let held = r.item(ARROWS);
        r.w.get_mut(held).unwrap().item.as_mut().unwrap().owner = c;
        r.w.get_mut(c).unwrap().inventory.push(held);
        r.w.get_mut(held).unwrap().state.insert("destroyable", 0);
        r.call(c, SET_ITEM_STACK_SIZE, &[O(held), I(0)]);
        assert!(!r.w.get(c).unwrap().inventory.contains(&held));
        r.w.destroy_due();
        assert!(r.w.get(held).is_some(), "not destroyable: kept");
    }

    /// `CCCreature::OnItemAdded` (0x006A2EE0, slot 7 of the possessor): an item added to a creature outside the party, or with
    /// no party, raises no INVENTORY_ADDED (the OR of 2 into the flags at 0x006A2F5B, which `RaiseInventoryAddedEvent`
    /// 0x00763100 tests at 0x00763123); a party member's is told.
    #[test]
    fn on_item_added_0x006a2ee0_tells_only_a_party_member() {
        const INVENTORY_ADDED: i32 = 6;
        let mut r = Rig::new();
        let hero = r.w.hero();
        let stranger = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        r.rows.templates.insert(
            "sword".into(),
            ItemTemplate {
                base_item: SWORD,
                stack: 1,
                ability: -1,
                ..Default::default()
            },
        );
        // CreateItemOnObject (212) into the backpack.
        let told = |r: &mut Rig, to: u32| {
            r.call(
                to,
                CREATE_ITEM_ON_OBJECT,
                &[resource("sword"), O(to), I(1), text(""), I(0), I(1)],
            );
            events(&mut r.w).into_iter().filter(|e| e.1 == INVENTORY_ADDED).count()
        };
        assert!(told(&mut r, hero) > 0, "a party member is told");
        assert_eq!(told(&mut r, stranger), 0, "a creature outside the party is not");
    }

    /// A rig whose arrows have a `Projectile` (column 0x15032BB nonzero), so a shot spends them.
    fn shooting_rig() -> Rig {
        let mut r = Rig::new();
        r.rows.ints.insert((6, "Projectile", ARROWS), 1);
        r
    }

    /// Arrows of `stack` equipped into RANGEDAMMO (slot 2) of `c`'s active set.
    fn arrows_worn(r: &mut Rig, c: u32, stack: i32) -> u32 {
        let arrows = r.item(ARROWS);
        r.w.get_mut(arrows).unwrap().item.as_mut().unwrap().stack = stack;
        assert!(r.equip(c, arrows, 2));
        arrows
    }

    fn stack_left(r: &Rig, item: u32) -> Option<i32> {
        r.w.get(item).and_then(|o| o.item.as_ref()).map(|i| i.stack)
    }

    /// `CCCreature::ConsumeAmmunition` (0x006A6740): an empty RANGEDAMMO ends the call (0x006A678E): nothing is made,
    /// even with a launcher in the main hand.
    #[test]
    fn consume_ammunition_0x006a6740_leaves_an_empty_slot_empty() {
        let mut r = shooting_rig();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        let made = r.slot(c, 2).unwrap();
        assert!(r.unequip(c, made));
        assert_eq!(r.slot(c, 2), None);
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert_eq!(
            r.slot(c, 2),
            None,
            "0x006A678E: no ammunition is made into an empty slot"
        );
    }

    /// `CCCreature::ConsumeAmmunition` (0x006A6740): made ammunition (+0x5D0) is neither spent nor replaced (0x006A67A1).
    #[test]
    fn consume_ammunition_0x006a6740_does_not_spend_made_ammunition() {
        let mut r = shooting_rig();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        let made = r.slot(c, 2).unwrap();
        let before = stack_left(&r, made);
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert_eq!(r.slot(c, 2), Some(made));
        assert_eq!(stack_left(&r, made), before);
    }

    /// `CCCreature::ConsumeAmmunition` (0x006A6740): ammunition whose base item has no `Projectile` is left as it is
    /// (0x006A67D6), the last one included.
    #[test]
    fn consume_ammunition_0x006a6740_leaves_ammunition_with_no_projectile() {
        let mut r = shooting_rig();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bolts = r.item(BOLTS);
        assert!(r.equip(c, bolts, 2));
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert_eq!(r.slot(c, 2), Some(bolts));
        assert_eq!(stack_left(&r, bolts), Some(1));
    }

    /// `CCCreature::ConsumeAmmunition` (0x006A6740): one is taken from a larger stack (`ItemLocation::Remove` 0x007619E0
    /// splits it off), the stack stays in its slot one smaller, and nothing is made over it (0x006A6821).
    #[test]
    fn consume_ammunition_0x006a6740_spends_one_from_a_stack() {
        let mut r = shooting_rig();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        let arrows = arrows_worn(&mut r, c, 5);
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert_eq!(r.slot(c, 2), Some(arrows));
        assert_eq!(stack_left(&r, arrows), Some(4));
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert_eq!(stack_left(&r, arrows), Some(3), "one per shot");
    }

    /// `CCCreature::ConsumeAmmunition` (0x006A6740): the one taken off a stack is a copy (`CCItem::SplitOff` in 0x007619E0),
    /// and INVENTORY_REMOVED names that copy, not the stack that stays worn.
    #[test]
    fn consume_ammunition_0x006a6740_tells_the_removal_of_the_split_copy() {
        let mut r = shooting_rig();
        let hero = r.w.hero();
        let arrows = arrows_worn(&mut r, hero, 5);
        events(&mut r.w);
        r.with(|f| crate::game::items::shot_fired(f, hero));
        let removed: Vec<u32> = events(&mut r.w)
            .into_iter()
            .filter(|e| e.1 == EVENT_INVENTORY_REMOVED)
            .map(|e| e.2)
            .collect();
        assert!(!removed.is_empty(), "the split copy's removal is told");
        assert!(!removed.contains(&arrows), "the worn stack is not the one removed");
        assert!(removed.iter().all(|&i| r.w.get(i).is_none()), "the copy is deleted");
    }

    /// `CCCreature::ConsumeAmmunition` (0x006A6740): an infinite stack (+0x650) counts as 0x7FFFFFFF in
    /// `ItemLocation::Remove` (0x007619E0), so the one taken is a copy and the stack keeps its size.
    #[test]
    fn consume_ammunition_0x006a6740_never_spends_an_infinite_stack() {
        let mut r = shooting_rig();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let arrows = arrows_worn(&mut r, c, 1);
        r.w.get_mut(arrows).unwrap().item.as_mut().unwrap().props.infinite = true;
        r.with(|f| crate::game::items::shot_fired(f, c));
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert_eq!(r.slot(c, 2), Some(arrows));
        assert_eq!(stack_left(&r, arrows), Some(1));
    }

    /// `CCCreature::ConsumeAmmunition` (0x006A6740): the last of a stack is taken out of RANGEDAMMO and deleted
    /// (0x007619E0 whole, 0x006A680C); with nothing in the main hand nothing is made (0x006A6838).
    #[test]
    fn consume_ammunition_0x006a6740_destroys_the_last_one() {
        let mut r = shooting_rig();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let arrows = arrows_worn(&mut r, c, 1);
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert!(r.w.get(arrows).is_none());
        assert_eq!(r.slot(c, 2), None, "0x006A6838: no launcher, nothing made");
    }

    /// `CCCreature::ConsumeAmmunition` (0x006A6740): with RANGEDAMMO emptied, a main-hand launcher's `Ammo` (column
    /// 0xE6203B7E) is made into the active set's slot (`MakeAmmunition` 0x006A0750 at 0x006A6882).
    #[test]
    fn consume_ammunition_0x006a6740_makes_the_launchers_ammunition_once_empty() {
        let mut r = shooting_rig();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let bow = r.item(BOW);
        assert!(r.equip(c, bow, 0));
        let arrows = arrows_worn(&mut r, c, 1);
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert!(r.w.get(arrows).is_none());
        let made = r.slot(c, 2).expect("ammunition made in the emptied slot");
        assert!(r.made(made));
        assert_eq!(r.w.get(made).unwrap().item.as_ref().unwrap().base_item, ARROWS);
    }

    /// `CCCreature::ConsumeAmmunition` (0x006A6740): a main-hand item whose `Ammo` is 0 makes nothing (0x006A6869).
    #[test]
    fn consume_ammunition_0x006a6740_makes_nothing_for_a_main_hand_with_no_ammo() {
        let mut r = shooting_rig();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let arrows = arrows_worn(&mut r, c, 1);
        // A sword (Ammo 0) put straight into the main hand, as equipping it would unequip the arrows.
        let sword = r.item(SWORD);
        r.w.get_mut(sword).unwrap().item.as_mut().unwrap().owner = c;
        r.w.get_mut(c).unwrap().equipped.insert(0, sword);
        r.with(|f| crate::game::items::shot_fired(f, c));
        assert!(r.w.get(arrows).is_none());
        assert_eq!(r.slot(c, 2), None, "0x006A6869: Ammo 0, nothing made");
        assert_eq!(r.slot(c, 0), Some(sword));
    }

    /// `CCCreature::HandleMessage_AcquireItemMessage` (0x006A70E0): the "Click" (GUI sound row 0x12, 0x006A7164) plays whenever the
    /// item exists, before the move; an id that is no item plays nothing.
    #[test]
    fn acquire_item_0x006a70e0_plays_the_click_for_an_item_that_exists() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        let chest = r.w.add(ObjectType::Placeable, "chest", "chest", r.area, Vec3::ZERO);
        let sword = r.item(SWORD);
        r.w.get_mut(sword).unwrap().item.as_mut().unwrap().owner = chest;
        r.w.get_mut(chest).unwrap().inventory.push(sword);
        let loot = r.with(|f| crate::game::items::loot::acquire_item(f, hero, sword));
        assert_eq!(loot.sound_row, Some(0x12));
        let none = r.with(|f| crate::game::items::loot::acquire_item(f, hero, 99_999));
        assert_eq!(none.sound_row, None);
    }

    /// `CCCreature::HandleMessage_DropItemMessage` (0x006A72E0): an id that is no item (`GetItemById` 0, 0x006A732A) does
    /// nothing and is not answered done (AL = 0, 0x006A73BD): the creature's pack is left as it is.
    #[test]
    fn drop_item_0x006a72e0_refuses_an_id_that_is_no_item() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        let sword = r.item(SWORD);
        assert!(r.with(|f| f.add_item(sword, hero)));
        assert!(!r.with(|f| crate::game::items::drop_item_gui(f, hero, 99_999)).done);
        assert!(r.w.get(sword).is_some());
        assert!(r.w.backpack(hero).contains(&sword));
    }

    /// 0x006A735B, 0x006A738F: an item in the creature's pack is taken out of it (`ForScript_RemoveItem(item, -1)`) and
    /// deleted (the moved item's slot 0 with 1); the drop answers done (AL = 1, 0x006A73A5).
    #[test]
    fn drop_item_0x006a72e0_destroys_an_item_in_the_pack() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        let sword = r.item(SWORD);
        assert!(r.with(|f| f.add_item(sword, hero)));
        assert!(r.with(|f| crate::game::items::drop_item_gui(f, hero, sword)).done);
        assert!(r.w.get(sword).is_none());
        assert!(!r.w.backpack(hero).contains(&sword));
    }

    /// 0x006A735B: an equipped item is taken out of its slot and deleted; the drop answers done.
    #[test]
    fn drop_item_0x006a72e0_destroys_an_equipped_item() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let sword = r.item(SWORD);
        assert!(r.equip(c, sword, 0));
        assert!(r.with(|f| crate::game::items::drop_item_gui(f, c, sword)).done);
        assert_eq!(r.slot(c, 0), None);
        assert!(r.w.get(sword).is_none());
    }

    /// `ForScript_RemoveItem` (0x00762100) answers success for an item with no holder (0x007621B6): it is deleted all the
    /// same and the drop answers done.
    #[test]
    fn drop_item_0x006a72e0_destroys_an_item_with_no_holder() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        let sword = r.item(SWORD);
        assert!(r.with(|f| crate::game::items::drop_item_gui(f, hero, sword)).done);
        assert!(r.w.get(sword).is_none());
    }

    /// 0x006A7338: the removal runs under the flag 0x400, so the holder's INVENTORY_REMOVED is delivered during the drop and
    /// none is left queued, where a plain removal queues one.
    #[test]
    fn drop_item_0x006a72e0_delivers_the_removal_at_once() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        let (plain, dropped) = (r.item(SWORD), r.item(SWORD));
        assert!(r.with(|f| f.add_item(plain, hero) && f.add_item(dropped, hero)));
        events(&mut r.w);
        let removed = |r: &mut Rig| {
            events(&mut r.w)
                .into_iter()
                .filter(|e| e.1 == EVENT_INVENTORY_REMOVED)
                .count()
        };
        r.with(|f| f.take_item(plain));
        assert!(removed(&mut r) >= 1, "fixture: a plain removal queues its event");
        assert!(r.with(|f| crate::game::items::drop_item_gui(f, hero, dropped)).done);
        assert_eq!(removed(&mut r), 0);
    }

    /// 0x006A739F: the global inventory flags are put back as they were before the drop: a flag already set is kept, and
    /// 0x400 (`DELIVER_NOW`) is not left set.
    #[test]
    fn drop_item_0x006a72e0_restores_the_inventory_flags() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        let sword = r.item(SWORD);
        assert!(r.with(|f| f.add_item(sword, hero)));
        r.w.inventory_flags = super::NO_NEW_MARK;
        assert!(r.with(|f| crate::game::items::drop_item_gui(f, hero, sword)).done);
        assert_eq!(r.w.inventory_flags, super::NO_NEW_MARK);
        assert_eq!(r.w.inventory_flags & super::DELIVER_NOW, 0);
    }

    /// 0x006A737C: after the removal the creature's quickbar takes one `UpdateQuickbarUsable` step, its cursor moved on; a
    /// drop of an id that is no item makes no step.
    #[test]
    fn drop_item_0x006a72e0_steps_the_quickbar() {
        let mut r = Rig::new();
        let hero = r.w.hero();
        crate::game::party::selection::set_selection(&mut r.w, hero, false);
        let mut bar = crate::gui::quickbar::Quickbar::default();
        for n in 0..3 {
            bar.slots.insert((0, n), QuickSlot::ability(POTION_ABILITY));
        }
        r.w.interface.quickbars.insert(hero, bar);
        r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, hero));
        let cursor = |r: &Rig| r.w.interface.quickbar_cursor.get(&hero).copied().unwrap_or(0);
        assert!(!r.with(|f| crate::game::items::drop_item_gui(f, hero, 99_999)).done);
        assert_eq!(cursor(&r), 0, "no item, no step");
        let sword = r.item(SWORD);
        assert!(r.with(|f| f.add_item(sword, hero)));
        assert!(r.with(|f| crate::game::items::drop_item_gui(f, hero, sword)).done);
        assert_eq!(cursor(&r), 1);
    }

    /// `CCCreature::CanEquipItemInSlot` (0x006AF630): a base item with no `EquippableSlots` cell reads as mask 0, so no slot takes
    /// it (0x006AF664); a damaged item the creature cannot use is refused whichever slot is asked, `FindLocationFor`'s search
    /// included (the use test is always made, 0x006AF6D3).
    #[test]
    fn can_equip_item_in_slot_0x006af630_refuses_a_missing_column_and_an_unusable_item() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let columnless = r.item(777);
        assert!(!r.equip(c, columnless, 0));
        assert!(!r.equip(c, columnless, 255));
        let sword = r.item(SWORD);
        r.w.get_mut(sword).unwrap().item.as_mut().unwrap().damaged = true;
        assert!(!r.equip(c, sword, 255));
        assert!(!r.equip(c, sword, 0));
        r.w.get_mut(sword).unwrap().item.as_mut().unwrap().damaged = false;
        assert!(r.equip(c, sword, 255));
    }

    /// `CCCreature::RemoveItemsByTag` (0x006B3410): where the backpack gave fewer than `n`, the equipment's move alone is returned
    /// (0x006B34CF) and so alone destroyed by the command: the items taken out of the backpack are destroyed by no one
    /// (0x006B350F drops the first move). Enough in the backpack, and they are destroyed.
    #[test]
    fn remove_items_by_tag_0x006b3410_returns_only_the_equipment_move_when_the_backpack_is_short() {
        let mut r = Rig::new();
        let c = creature(&mut r.w, r.area, 0, Vec3::ZERO);
        let worn = r.item(SWORD);
        assert!(r.equip(c, worn, 0));
        let packed = r.item(SWORD);
        assert!(r.unequip(c, packed), "into the backpack");
        assert_eq!(r.slot(c, 0), Some(worn));
        assert_eq!(r.call(c, REMOVE_ITEMS_BY_TAG, &[O(c), S("i".into()), I(1)]), []);
        // `ForScript_RemoveItemsByTag` 0x007621E0: each item's slot 0x198 with 0, its destroy queued (0x00762222).
        assert!(
            r.w.get(packed).unwrap().destroy_pending,
            "enough in the backpack: its destroy asked"
        );
        r.w.destroy_due();
        assert!(r.w.get(packed).is_none(), "enough in the backpack: destroyed");
        assert!(r.w.get(worn).is_some());
        let packed = r.item(SWORD);
        assert!(r.unequip(c, packed));
        assert_eq!(r.call(c, REMOVE_ITEMS_BY_TAG, &[O(c), S("i".into()), I(2)]), []);
        assert!(r.w.backpack(c).is_empty(), "taken out of the backpack");
        r.w.destroy_due();
        assert!(
            r.w.get(packed).is_some_and(|o| !o.destroy_pending),
            "and destroyed by no one"
        );
        assert!(r.w.get(worn).is_none(), "the equipment's move is destroyed");
    }

    /// `Equipment::SwitchToSet` (0x007977D0, 0x0079780C): a set at or past the set count (two) changes nothing.
    #[test]
    fn switch_to_set_0x007977d0_ignores_a_set_past_the_count() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        call(&mut w, c, 273, &[O(c), I(5)]);
        assert_eq!(w.get(c).unwrap().state.get("weapon_set").copied().unwrap_or(0), 0);
    }

    /// `SlotItemLocation::PositionToLocation` (0x00797420) converts the saved Position with the x87 rounding set toward zero
    /// (`OR 0xC00` at 0x00797432): a fractional slot or set is truncated, not rounded.
    #[test]
    fn position_to_location_0x00797420_truncates_toward_zero() {
        assert_eq!(
            crate::game::items::saved::position_to_location(Vec2::new(2.0, 1.0)),
            (2, 1)
        );
        assert_eq!(
            crate::game::items::saved::position_to_location(Vec2::new(2.7, 0.5)),
            (2, 0)
        );
        assert_eq!(
            crate::game::items::saved::position_to_location(Vec2::new(-0.9, 1.99)),
            (0, 1)
        );
    }

    /// `GetItemsInInventory` (0x00672410) lists a creature's `Inventory` by `Inventory::CreateIterator` (0x00740530), which
    /// appends the Backpack (+0x4) and the PlotItems (+0x14) and never the Money: a copper item is not listed, with
    /// bIgnorePlotItems or without, while a plot item is listed unless the flag is set.
    #[test]
    fn get_items_in_inventory_0x00672410_never_lists_copper() {
        const COPPER: i32 = 17;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let add = |w: &mut World, base_item: i32, plot: bool| {
            let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
            let mut data = ItemData::of(&ItemTemplate {
                base_item,
                stack: 1,
                ..Default::default()
            });
            data.owner = c;
            data.plot = plot;
            w.get_mut(item).unwrap().item = Some(data);
            w.get_mut(c).unwrap().inventory.push(item);
            item
        };
        let (plain, plot) = (add(&mut w, 1, false), add(&mut w, 1, true));
        add(&mut w, COPPER, false);
        let list = |w: &mut World, ignore_plot: i32| {
            let got = call(
                w,
                c,
                GET_ITEMS_IN_INVENTORY,
                &[O(c), I(0), I(0), S(Arc::from("")), I(ignore_plot)],
            );
            let [Value::Array(_, items)] = got.as_slice() else {
                panic!("{got:?}")
            };
            items.to_vec()
        };
        assert_eq!(list(&mut w, 0), [O(plain), O(plot)]);
        assert_eq!(list(&mut w, 1), [O(plain)]);
    }
}
