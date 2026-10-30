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
//! An item's own properties (the `.uti`'s PropertiesList, AddItemProperty) are item_props.rs's. An item's heraldry is
//! kept (SetItemHeraldry); the model it repaints is the host's.

use crate::attack::RANGED_CAP;
use crate::events::{EventData, Queued};
use crate::functions::Functions;
use crate::game::Data;
use crate::machine::Machine;
use crate::properties::MODIFIER;
use crate::value::{OBJECT_INVALID, Value};
use crate::world::{Locals, ObjectType, World};

/// script.ldf's `INVENTORY_SLOT_*` the engine treats apart.
pub const SLOT_MAIN: i32 = 0;
pub const SLOT_OFFHAND: i32 = 1;
pub const SLOT_RANGEDAMMO: i32 = 2;
pub const SLOT_BITE: i32 = 13;
pub const SLOT_INVALID: i32 = 255;

/// A creature's state key for its weapon style: the exe's field, `creature+0xC60` (the combat data) `+0x5C`, which
/// `GetWeaponStyle` (`0x006A3C30`) reads and `0x007C3600` writes; 0 from construction.
const WEAPON_STYLE: &str = "weapon_style";

/// The slots each weapon set has its own of (the rest are the creature's whatever the set).
const WEAPON_SLOTS: [i32; 3] = [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO];

/// The m2da tables items read: bitm_base, materialtypes, itemstatdefines, itemstats,
/// materialrules (DAOLib dev/gda_tables.csv).
const BITM_BASE: i32 = 6;
const MATERIAL_TYPES: i32 = 89;
const ITEM_STAT_DEFINES: i32 = 109;
const ITEM_STATS: i32 = 110;
const MATERIAL_RULES: i32 = 159;
/// TS_Material: the materials of each material progression, by level (`ScaleEquippedItems`).
const TS_MATERIAL: i32 = 199;
/// apr_base, the appearances.
const TABLE_APPEARANCE: i32 = 2;
/// areadata, the areas by their AREA_ID.
const TABLE_AREA_DATA: i32 = 225;

/// script.ldf's `EVENT_TYPE_*` of items.
pub(crate) const EVENT_INVENTORY_ADDED: i32 = 6;
pub(crate) const EVENT_INVENTORY_REMOVED: i32 = 7;
const EVENT_EQUIP: i32 = 11;
pub(crate) const EVENT_UNEQUIP: i32 = 12;

/// bitm_base's Type: a melee weapon, a shield, a staff, ammunition.
const TYPE_MELEE: i32 = 2;
const TYPE_SHIELD: i32 = 3;
const TYPE_STAFF: i32 = 5;
const TYPE_AMMO: i32 = 7;

/// script.ldf's `GET_ITEMS_OPTION_*`.
const OPTION_BACKPACK: i32 = 0;
const OPTION_EQUIPPED: i32 = 2;

/// An item template (`.uti`) as an item is made from it.
#[derive(Clone, Debug, Default)]
pub struct ItemTemplate {
    /// Its BaseItem, a row of bitm_base.
    pub base_item: i32,
    /// Its Material: a row of materialtypes (the item's MaterialType).
    pub material: i32,
    pub material_progress: i32,
    /// Its StackSize, 1 where it has none.
    pub stack: i32,
    pub tag: String,
    /// Its Cost.
    pub value: i32,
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
    /// Its CraftingRecipeID: a recipe's row of crafting_recipes (the template load 0x007572D0 reads it at 0x0075760F
    /// into the item's +0x670, the data tree's `RecipeID`; DAOLib dev/ITEMS.md, 806d525; 0 where the template has none).
    pub crafting_recipe: i32,
}

/// One of a creature template's items: its `.uti`, its slot (the entry's GFF3 struct ID, an
/// `INVENTORY_SLOT_*`; 255 in the backpack's list), its weapon set (SetNumber, -1 where absent),
/// the entry's StackSize and its Droppable and Stealable, which go over the template's.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateItem {
    pub resref: String,
    /// The entry's StackSize (1 where it has none).
    pub stack: i32,
    pub slot: i32,
    pub set: i32,
    pub droppable: bool,
    pub stealable: bool,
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
    pub heraldry: i32,
    pub value: i32,
    pub ability: i32,
    /// What its stats added to its wearer's property modifiers while equipped: (property,
    /// amount), taken off as they were put on.
    pub applied: Vec<(i32, f32)>,
    /// What a save keeps of the item beyond its template: kept as saved, not yet interpreted (issue #20).
    pub props: ItemProps,
    /// Its rune slots (the exe's +0x4BC, `RuneSlots` to the interface): each the id of the rune attached there, or
    /// OBJECT_INVALID for an empty one (the exe's -1); sized by the material's setter (runes.rs).
    pub runes: Vec<u32>,
}

/// An item's saved properties (ItemProperties, their powers and effect ids, sub-items, the crafting recipe, infinite):
/// the lists of the engine's item object, kept so that a save written again holds them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemProps {
    pub properties: Vec<i32>,
    pub powers: Vec<i32>,
    pub property_effects: Vec<i32>,
    pub subitems: Vec<String>,
    pub crafting_recipe: i32,
    pub infinite: bool,
}

impl ItemData {
    pub fn of(t: &ItemTemplate) -> Self {
        // The template's list goes through the same appender as AddItemProperty (0x00756800, called inside the template
        // load 0x007572D0 at 0x007577A8 and 0x007577D3; ITEMS.md), which refuses an id the item has; ids and powers not above 0 are dropped as that command drops them.
        let mut properties: Vec<(i32, i32)> = Vec::new();
        for p in t.properties.iter().filter(|p| p.0 > 0 && p.1 > 0) {
            if !properties.iter().any(|q| q.0 == p.0) {
                properties.push(*p);
            }
        }
        Self {
            base_item: t.base_item,
            material: t.material,
            material_progress: t.material_progress,
            stack: t.stack.max(1),
            owner: OBJECT_INVALID,
            droppable: true,
            stealable: false,
            indestructible: false,
            irremovable: false,
            plot: t.plot,
            unique: t.unique,
            damaged: t.damaged,
            made: false,
            heraldry: t.heraldry,
            value: t.value,
            ability: t.ability,
            applied: Vec::new(),
            props: ItemProps {
                property_effects: vec![-1; properties.len()],
                properties: properties.iter().map(|p| p.0).collect(),
                powers: properties.iter().map(|p| p.1).collect(),
                crafting_recipe: t.crafting_recipe,
                ..ItemProps::default()
            },
            runes: Vec::new(),
        }
    }
}

/// An item destroyed leaves whoever held it: out of its slot or inventory, what its stats added
/// to the wearer's modifiers taken off (World::destroy, which has no scripts to tell).
pub(crate) fn release(world: &mut World, id: u32, item: &ItemData) {
    let Some(owner) = world.get_mut(item.owner) else {
        return;
    };
    owner.equipped.retain(|_, i| *i != id);
    owner.weapon_sets.retain(|_, i| *i != id);
    owner.inventory.retain(|i| *i != id);
    for (p, v) in &item.applied {
        *owner.properties.entry((*p, MODIFIER)).or_insert(0.0) -= v;
    }
}

/// A creature's active weapon set (`SwitchWeaponSet`'s, combat.rs), 0 until switched.
fn active_set(world: &World, creature: u32) -> i32 {
    world
        .get(creature)
        .and_then(|o| o.state.get("weapon_set"))
        .copied()
        .unwrap_or(0)
}

/// A creature's weapon set switched as `CommandSwitchWeaponSet`'s sub-action 22 does it
/// (`CCCreature::ForScript_SwitchWeaponSet` 0x006A8FA0, commands.md): -1 the next set after the
/// active one, a set past the creature's two (compared unsigned) nothing. With the caller's scripts and
/// tables, so the switch's UNEQUIP and EQUIP reach the creature's script: player_core's handlers take a
/// conditioned mode off and put the item set's bonus on (#321).
pub fn switch_weapon_set(f: &mut Functions<'_>, creature: u32, set: i32) {
    const SETS: i32 = 2;
    let next = if set == -1 {
        (active_set(f.world, creature) + 1) % SETS
    } else {
        set
    };
    if (next as u32) < SETS as u32 {
        f.switch_weapon_set(creature, next);
    }
}

/// What an object holds in a slot of a weapon set (-1 the active one).
fn in_slot(world: &World, creature: u32, slot: i32, set: i32) -> Option<u32> {
    let o = world.get(creature)?;
    if set < 0 || set == active_set(world, creature) || !WEAPON_SLOTS.contains(&slot) {
        o.equipped.get(&slot).copied()
    } else {
        o.weapon_sets.get(&(set, slot)).copied()
    }
}

/// What a creature holds in its active set's main and off hands, by bitm_base's Type (0 for an empty hand), and whether
/// the main hand's is two-handed (`EquippableSlots == 1`, 0x00A664C0): the use conditions' read (combat.rs), over the world
/// and the tables alone.
pub(crate) fn hand_types(world: &World, data: Option<&dyn Data>, creature: u32) -> (i32, i32, bool) {
    let set = active_set(world, creature);
    let column = |i: u32, c: &str| {
        let base = world.get(i)?.item.as_ref()?.base_item;
        data?.m2da_int(BITM_BASE, c, base, "")
    };
    let main = in_slot(world, creature, SLOT_MAIN, set);
    let off = in_slot(world, creature, SLOT_OFFHAND, set);
    let kind = |i: Option<u32>| i.and_then(|i| column(i, "Type")).unwrap_or(0);
    (
        kind(main),
        kind(off),
        main.is_some_and(|m| column(m, "EquippableSlots") == Some(1)),
    )
}

/// `GetItemStat`: itemstats at the base item's row, the stat's column (itemstatdefines' Label),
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
    let factor = if material > 0 {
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

/// The getters of an item's own values (one object, an int back): base type, stack size, equip
/// slot, indestructible, material, value, unique, stealable, ability, material progression,
/// droppable; heraldry, irremovable, damaged, and the maximum stack size. 0 for no item.
const GETTERS: &[u16] = &[
    135, 300, 358, 378, 136, 291, 368, 641, 190, 369, 295, 171, 376, 646, 299,
];

/// The setters of an item's own values (an object and an int): material type, stack size,
/// droppable, irremovable, indestructible, damaged.
const SETTERS: &[u16] = &[137, 301, 296, 375, 377, 645, 172];

/// Functions that take their arguments and do nothing yet, by number and argument count.
const NOTHING_YET: &[(u16, u8)] = &[
    // AddItemVisualEffect, RemoveItemVisualEffect, RemoveAllItemVisualEffects: kept in the item's effect record
    // (effects.rs); taken before this list in item_function.
    (780, 2),
    (782, 2),
    (783, 1),
];

/// An item's state keys for where `StorePartyInventory` and `StoreFollowerInventory` put it: the
/// party's or the follower's id, and the follower's slot and weapon set (the exe's map at
/// party+0x434: DAOLib dev/script_commands/inventory.md). Never erased, as the exe's are not.
const STORED_FOR: &str = "stored_for";
const STORED_SLOT: &str = "stored_slot";
const STORED_SET: &str = "stored_set";

/// SetMaxInventorySize's bounds (0x007CA4F0).
const MAX_INVENTORY: i32 = 125;

/// The stores' getters and setters (stores.md): GetStoreMoney, GetStoreMaxBuyPrice, GetStoreMarkUp, GetStoreMarkDown and
/// SetStoreMoney, SetStoreMaxBuyPrice, SetStoreMarkUp, SetStoreMarkDown. A store's values are `StoreData` (store.rs).
const STORE_GETTERS: [u16; 4] = [448, 450, 452, 313];
const STORE_SETTERS: [u16; 4] = [449, 451, 453, 314];

/// GetItemsInInventory's number (script.ldf).
const ITEMS_IN_INVENTORY: u16 = 180;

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

/// The equip screen's `GUI.SelectedChar.EquipItem <item> <slot>` (255: the item's own slot): the item, from
/// wherever it is held, equipped on the creature in its active weapon set (`CCCreature::Equip`). False where
/// the slot does not take it.
pub fn equip_item(f: &mut Functions<'_>, creature: u32, item: u32, slot: i32) -> bool {
    f.equip(creature, item, slot, -1)
}

/// `GUI.SelectedChar.UnequipItem <item>` (`CCCreature::Unequip`): the item out of its slot into the backpack.
pub fn unequip_item(f: &mut Functions<'_>, item: u32) -> bool {
    f.unequip(item)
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

/// `GUI.SelectedChar.DropItem <item>`: the item out of whoever holds it and destroyed (the panel's destroy).
pub fn destroy_item(f: &mut Functions<'_>, item: u32) {
    f.remove_and_destroy(item);
}

impl Functions<'_> {
    pub(crate) fn item(&self, id: u32) -> Option<&ItemData> {
        self.world.get(id)?.item.as_ref()
    }

    pub(crate) fn item_mut(&mut self, id: u32) -> Option<&mut ItemData> {
        self.world.get_mut(id)?.item.as_mut()
    }

    /// A bitm_base int of an item's base item.
    pub(crate) fn base_column(&self, item: u32, column: &str) -> Option<i32> {
        let base = self.item(item)?.base_item;
        self.data?.m2da_int(BITM_BASE, column, base, "")
    }

    /// The range of a creature's ranged attack: the main hand's weapon where it is a staff, a bow or a crossbow
    /// (bitm_base `Type` 5 or 6, the attack command's own test, `0x00742FD0`; DAOLib dev/TURN_BASED.md), its
    /// `Range` capped at 60 m (`0x0069F330`); none for a creature that attacks in melee.
    pub(crate) fn ranged_attack_range(&self, creature: u32) -> Option<f32> {
        let main = in_slot(self.world, creature, SLOT_MAIN, active_set(self.world, creature))?;
        matches!(self.base_column(main, "Type"), Some(5 | 6))
            .then(|| self.base_float(main, "Range").unwrap_or(0.0).min(RANGED_CAP))
    }

    /// The bitm_base `Type` of the main hand's weapon of the active set (item +0x6E0): 5 staff, 6 bow or crossbow.
    pub(crate) fn main_hand_type(&self, creature: u32) -> Option<i32> {
        let main = in_slot(self.world, creature, SLOT_MAIN, active_set(self.world, creature))?;
        self.base_column(main, "Type")
    }

    /// The prj_base row of the projectile a creature's weapon shoots (`0x006B6FF1..0x006B709B`, DAOLib dev/COMBAT.md "A
    /// shot's projectile"): bitm_base's `Projectile` of the base item of the item in RANGEDAMMO (slot 2) of the
    /// active set, replaced by the main hand's local `PROJECTILE_OVERRIDE` where that is not 0, and read only where
    /// there is an ammunition item. The weapon's own `Projectile` is never read. None for no ammunition or a row of 0
    /// (the shot goes straight to its impact). The slot is the engine's own to fill ([`Self::default_ammo`]).
    pub(crate) fn weapon_projectile(&self, creature: u32) -> Option<i32> {
        let set = active_set(self.world, creature);
        let ammo = in_slot(self.world, creature, SLOT_RANGEDAMMO, set)?;
        let mut row = self.base_column(ammo, "Projectile").unwrap_or(0);
        let local = in_slot(self.world, creature, SLOT_MAIN, set)
            .and_then(|main| self.world.get(main))
            .and_then(|o| o.locals.ints.get("PROJECTILE_OVERRIDE").copied())
            .unwrap_or(0);
        if local != 0 {
            row = local;
        }
        (row > 0).then_some(row)
    }

    /// The effect row attached to a weapon's projectile (+0x4AC): the ammunition item's local `ITEM_CRUST` (well-known
    /// variable 10), 0 for none.
    pub(crate) fn weapon_projectile_crust(&self, creature: u32) -> i32 {
        in_slot(self.world, creature, SLOT_RANGEDAMMO, active_set(self.world, creature))
            .and_then(|ammo| self.world.get(ammo))
            .and_then(|o| o.locals.ints.get("ITEM_CRUST").copied())
            .unwrap_or(0)
    }

    /// The projectile row of an ability's launch: a weapon's (an archer's shot, `abi_base` `Flags` bit 0,
    /// `0x006B71B8`) or the ability's own `Projectile` (`ability.projectile`), 0 for none.
    pub(crate) fn ability_projectile(&self, caster: u32, ability: &crate::ability::AbilityRow) -> i32 {
        if ability.flags & 1 != 0 {
            self.weapon_projectile(caster).unwrap_or(0)
        } else {
            ability.projectile
        }
    }

    /// The engine's ammunition step (`0x006A6810`, DAOLib dev/COMBAT.md "Where it is made"): where a weapon set's
    /// main hand has a non-zero `Ammo` and the set's RANGEDAMMO is empty or holds another base item, an item of that
    /// base item marked made (`0x006A0750`, item +0x5D0) is equipped there. Run on every add to the equipment of a
    /// launcher (`Equipment` slot 21, 0x00797D10), after a real ammunition item is taken off, after a shot, and after
    /// a load (made ammunition is never saved). Not run on a weapon set's switch: each set keeps its own. Another
    /// base item's ammunition already there is taken off first (a real one goes to the pack, a made one is destroyed).
    pub(crate) fn default_ammo(&mut self, creature: u32, set: i32) {
        let set = if set < 0 { active_set(self.world, creature) } else { set };
        let Some(main) = in_slot(self.world, creature, SLOT_MAIN, set) else {
            return;
        };
        let want = self.base_column(main, "Ammo").unwrap_or(0);
        if want <= 0 {
            return;
        }
        if let Some(ammo) = in_slot(self.world, creature, SLOT_RANGEDAMMO, set) {
            if self.item(ammo).is_some_and(|i| i.base_item == want) {
                return;
            }
            self.unequip_in(ammo, false);
        }
        let id = self.world.add(ObjectType::Item, "", "", OBJECT_INVALID, [0.0; 3]);
        let template = ItemTemplate {
            base_item: want,
            stack: 1,
            ability: -1,
            ..ItemTemplate::default()
        };
        let mut data = ItemData::of(&template);
        data.made = true;
        // Not droppable: 0x006A0750 clears the new item's +0x4B0, so a corpse's made ammunition is no loot for
        // `HasLootableItems` (0x006A90D0) and makes no body bag (#320).
        data.droppable = false;
        if let Some(o) = self.world.get_mut(id) {
            o.item = Some(data);
        }
        if !self.equip(creature, id, SLOT_RANGEDAMMO, set) {
            self.remove_and_destroy(id);
        }
    }

    /// Whether an item is the engine's made ammunition.
    fn is_made(&self, item: u32) -> bool {
        self.item(item).is_some_and(|i| i.made)
    }

    /// A weapon shot's Projectile Fire (`0x006985A0` after `0x006AFA40`, weapon path only): a real ammunition item
    /// with a `Projectile` loses one and is deleted when its stack runs out (made ammunition is skipped, `0x00762100`),
    /// then, with RANGEDAMMO empty, ammunition is made.
    pub(crate) fn shot_fired(&mut self, creature: u32) {
        let set = active_set(self.world, creature);
        if let Some(ammo) = in_slot(self.world, creature, SLOT_RANGEDAMMO, set)
            && !self.is_made(ammo)
            && self.base_column(ammo, "Projectile").unwrap_or(0) > 0
        {
            let left = self.item(ammo).map_or(0, |i| i.stack) - 1;
            if left > 0 {
                if let Some(i) = self.item_mut(ammo) {
                    i.stack = left;
                }
            } else {
                self.inventory_event(EVENT_INVENTORY_REMOVED, creature, ammo);
                self.remove_and_destroy(ammo);
            }
        }
        self.default_ammo(creature, set);
    }

    /// The made ammunition of a creature's weapon set destroyed (`0x006A5CD0`): out of its slot, no event but UNEQUIP.
    fn destroy_made_ammo(&mut self, creature: u32, set: i32) {
        if let Some(ammo) = in_slot(self.world, creature, SLOT_RANGEDAMMO, set)
            && self.is_made(ammo)
        {
            self.remove_and_destroy(ammo);
        }
    }

    /// The weapon set an equipped item is in.
    fn set_of(&self, creature: u32, item: u32) -> Option<i32> {
        let o = self.world.get(creature)?;
        if o.equipped.values().any(|i| *i == item) {
            return Some(active_set(self.world, creature));
        }
        o.weapon_sets
            .iter()
            .find(|(_, i)| **i == item)
            .map(|((set, _), _)| *set)
    }

    /// bitm_base's PiercingType of the base item in a creature's main hand (1 blade, 2 blunt: the deathblow's weapon key,
    /// `0x00745F11` to `0x00745F3A`); none for an empty hand.
    pub(crate) fn main_hand_piercing(&self, creature: u32) -> Option<i32> {
        let main = in_slot(self.world, creature, SLOT_MAIN, active_set(self.world, creature))?;
        self.base_column(main, "PiercingType")
    }

    /// bitm_base's StackSize of an item's base item; 0 where it has none.
    pub(crate) fn max_stack(&self, item: u32) -> i32 {
        self.base_column(item, "StackSize").unwrap_or(0)
    }

    /// Whether an item stacks (0x00753C60, DAOLib dev/script_commands/items.md): not being
    /// destroyed, and its StackSize above 1.
    pub(crate) fn stacks(&self, item: u32) -> bool {
        self.world.get(item).is_some_and(|o| o.destroy_at.is_none()) && self.max_stack(item) > 1
    }

    /// An item's count where items are counted: its stack for one that stacks, else 1.
    fn count_of(&self, item: u32) -> i32 {
        if self.stacks(item) {
            self.item(item).map_or(0, |i| i.stack)
        } else {
            1
        }
    }

    /// What can hold items (the exe's item possessor, 0x005D5C20: a creature, a placeable, the
    /// party or a store).
    pub(crate) fn possessor(&self, o: u32) -> bool {
        self.world.get(o).is_some_and(|o| {
            matches!(
                o.kind,
                ObjectType::Creature | ObjectType::Placeable | ObjectType::Store | ObjectType::Party
            )
        })
    }

    /// An item out of whoever holds it into a placeable's inventory, as `StorePartyInventory` and
    /// `StoreFollowerInventory` (`0x00638D10`, `0x00638EB0`) move it: they set the global flag 0x100
    /// alone (`0x00638E2E`, `0x00638FF3`), which only makes the CanAdd and CanRemove wrappers pass
    /// (ITEMS.md); the inventory events are silenced by 0x2 alone, so INVENTORY_REMOVED (to the
    /// holder) and INVENTORY_ADDED (to the placeable) are raised for each item, as a script's
    /// MoveItem raises them. UNEQUIP only where the item was in the active set's slots (the
    /// Equipment remove callback, `0x00797E20`, acts for the active set alone); an item of another
    /// set is carried out with no UNEQUIP and no change of stats (DAOLib dev/ITEMS.md, "Read for
    /// DAOParagonEngine #169 (items)").
    fn stow(&mut self, item: u32, placeable: u32) {
        let (from, slot) = self.detach(item);
        self.put_in(placeable, item);
        if let Some(slot) = slot {
            self.equip_event(EVENT_UNEQUIP, from, item, slot);
        }
        self.inventory_event(EVENT_INVENTORY_REMOVED, from, item);
        self.inventory_event(EVENT_INVENTORY_ADDED, placeable, item);
    }

    /// A bitm_base float of an item's base item.
    fn base_float(&self, item: u32, column: &str) -> Option<f32> {
        let base = self.item(item)?.base_item;
        self.data?.m2da_float(BITM_BASE, column, base, "")
    }

    /// `GetWeaponAttackRating` (693), `GetWeaponBaseDamage` (699) and
    /// `GetWeaponArmorPenetration` (703), which share `0x0066A3B0` (DAOLib dev/ITEMS.md, read): the
    /// weapon in the hand (1 the main, else the off hand), one bitm_base column at its base item:
    /// CombatRating, BaseDamage, and `ArmourPenetration`, a column bitm_base does not have, so
    /// always 0. No material, no attributes; 0 for no weapon. Seen in play (Eluvian, 2026-10-18:
    /// Valor's longsword 2, 7 and 0, his kite shield 0 and 0, a dagger 1.5 and 1).
    pub(crate) fn weapon_column(&self, creature: u32, main_hand: bool, command: u16) -> f32 {
        let slot = if main_hand { SLOT_MAIN } else { SLOT_OFFHAND };
        let Some(weapon) = in_slot(self.world, creature, slot, -1) else {
            return 0.0;
        };
        match command {
            693 => self.base_float(weapon, "CombatRating").unwrap_or(0.0),
            699 => self.base_column(weapon, "BaseDamage").unwrap_or(0) as f32,
            _ => self.base_float(weapon, "ArmourPenetration").unwrap_or(0.0),
        }
    }

    /// `ScaleEquippedItems` (386, `0x006664D0` to `0x006A88F0`), read in the exe by lib-agent-2
    /// (2026-10-18, lib-agent-2-scalepass.md): nothing for anything not a creature, for a level 0
    /// once the creature's ItemsScaled is set (`+0xCC4`, which the spawn's call sets), for a
    /// non-combatant (its Combatant, `+0xBD4`) or a party member. Else ItemsScaled is set, before
    /// any item is looked at; a level 0 or less takes the area's areadata `TargetLevel` (table
    /// 225, the area's AREA_ID row; -1 where it cannot be read), and does nothing where the area
    /// has no AREA_ID. The column is level / 3 (signed, toward zero), ts_material's
    /// `Material<column + 1>`; a column outside 0 to 7 (a level of 24 or more, or -3 or less)
    /// ends the call. Each item in slots 0, 1, 2, 4, 5, 6, 7, 9, 10, 11, 12 and 13 of the active
    /// set (not the cloak, nor Shale's or the dog's) whose bitm_base `ShowMaterial` is set and
    /// whose MaterialProgress is not 0 takes that cell's material, a 0 or unread cell skipping
    /// it, by `SetItemMaterialType` even where the material is the same (its stats off and on).
    pub(crate) fn scale_equipped_items(&mut self, creature: u32, level: i32) {
        let Some(o) = self.world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
            return;
        };
        if (o.creature.items_scaled && level == 0)
            || o.state.get("combatant").copied().unwrap_or(0) != 0
            || crate::party::in_party(self.world, creature)
        {
            return;
        }
        let area = o.area;
        if let Some(o) = self.world.get_mut(creature) {
            o.creature.items_scaled = true;
        }
        let area_id = self
            .world
            .get(area)
            .and_then(|a| a.locals.ints.get("AREA_ID").copied())
            .unwrap_or(0);
        if area_id == 0 && level <= 0 {
            return;
        }
        let Some(data) = self.data else { return };
        let level = if level > 0 {
            level
        } else {
            data.m2da_int(TABLE_AREA_DATA, "TargetLevel", area_id, "").unwrap_or(-1)
        };
        let column = level / 3;
        if !(0..8).contains(&column) {
            return;
        }
        for slot in [0, 1, 2, 4, 5, 6, 7, 9, 10, 11, 12, 13] {
            let Some(item) = in_slot(self.world, creature, slot, -1) else {
                continue;
            };
            let progression = self.item(item).map_or(0, |i| i.material_progress);
            if self.base_column(item, "ShowMaterial").unwrap_or(0) == 0 || progression == 0 {
                continue;
            }
            let material = data
                .m2da_int(TS_MATERIAL, &format!("Material{}", column + 1), progression, "")
                .unwrap_or(0);
            if material != 0 {
                self.set_material(item, material);
            }
        }
    }

    /// `GetItemStat` of an item; 0 for no item or no tables.
    pub(crate) fn item_stat(&self, item: u32, stat: i32) -> f32 {
        match (self.data, self.item(item)) {
            (Some(data), Some(i)) => stat_of(data, i.base_item, i.material, stat),
            _ => 0.0,
        }
    }

    /// Makes an item from its template, held by no one; none where there is no such template.
    pub(crate) fn make_item(&mut self, resref: &str) -> Option<u32> {
        let resref = resref.to_ascii_lowercase();
        let resref = resref.strip_suffix(".uti").unwrap_or(&resref);
        let t = self.data?.item_template(resref)?;
        let tag = if t.tag.is_empty() { resref } else { &t.tag };
        let id = self.world.add(ObjectType::Item, tag, resref, OBJECT_INVALID, [0.0; 3]);
        let o = self.world.get_mut(id)?;
        o.item = Some(ItemData::of(&t));
        o.script = t.script;
        o.locals = t.locals;
        // The template load sets the material through SetItemMaterialType (0x007572D0 calls 0x00756540 at 0x00757558),
        // which sizes the rune slots.
        self.fit_runes(id);
        Some(id)
    }

    /// Puts an item in an object's inventory (the backpack): the party's for a pool member, which then
    /// is the item's owner (the exe's item +0x4A8 names the inventory's owner); the item takes the
    /// object's area and place.
    pub(crate) fn put_in(&mut self, to: u32, item: u32) {
        let holder = self.world.pack_of(to);
        let Some(o) = self.world.get_mut(holder) else {
            return;
        };
        if !o.inventory.contains(&item) {
            o.inventory.push(item);
        }
        let (area, position) = self
            .world
            .get(to)
            .map_or((OBJECT_INVALID, [0.0; 3]), |o| (o.area, o.position));
        if let Some(o) = self.world.get_mut(item) {
            o.area = area;
            o.position = position;
            if let Some(i) = &mut o.item {
                i.owner = holder;
            }
        }
    }

    /// Takes an item off whoever holds it: out of its slot (what its stats added taken off) or
    /// its inventory. Answers the holder and the slot it was equipped in (of the active set),
    /// for the caller to raise UNEQUIP once the item is where it goes.
    pub(crate) fn detach(&mut self, item: u32) -> (u32, Option<i32>) {
        let owner = self.item(item).map_or(OBJECT_INVALID, |i| i.owner);
        let set = self.set_of(owner, item);
        let mut slot = None;
        if let Some(o) = self.world.get_mut(owner) {
            slot = o.equipped.iter().find(|(_, i)| **i == item).map(|(s, _)| *s);
            if let Some(s) = slot {
                o.equipped.remove(&s);
            }
            o.weapon_sets.retain(|_, i| *i != item);
            o.inventory.retain(|i| *i != item);
        }
        if slot.is_some() {
            self.remove_stats(owner, item);
        }
        if let Some(i) = self.item_mut(item) {
            i.owner = OBJECT_INVALID;
        }
        // A launcher taken off destroys its set's made ammunition (`Equipment` slot 22, 0x00797E20).
        if let Some(set) = set
            && self.base_column(item, "Ammo").unwrap_or(0) != 0
        {
            self.destroy_made_ammo(owner, set);
        }
        (owner, slot)
    }

    /// Adds an equipped item's stats to its wearer's property modifiers, and keeps what it added.
    fn add_stats(&mut self, creature: u32, item: u32) {
        let (Some(data), Some(i)) = (self.data, self.item(item)) else {
            return;
        };
        let stats = stats_of(data, i.base_item, i.material);
        for (p, v) in &stats {
            self.update_property(creature, *p, MODIFIER, *v);
        }
        if let Some(i) = self.item_mut(item) {
            i.applied = stats;
        }
        self.apply_item_properties(creature, item);
    }

    /// Takes off what [`Self::add_stats`] put on: the stats from the wearer's property modifiers, and the item's own
    /// properties' effects (item_props.rs).
    fn remove_stats(&mut self, creature: u32, item: u32) {
        let applied = self.item_mut(item).map(|i| std::mem::take(&mut i.applied));
        for (p, v) in applied.unwrap_or_default() {
            self.update_property(creature, p, MODIFIER, -v);
        }
        self.unapply_item_properties(creature, item);
    }

    /// EQUIP or UNEQUIP, delivered at once to the creature: object 0 the item, int 0 the slot,
    /// int 1 the global flag bit (not read: 0). First, as the creature's item-equipped and
    /// -unequipped handlers do, its weapon condition and the passives on it (properties.rs).
    pub(crate) fn equip_event(&mut self, kind: i32, creature: u32, item: u32, slot: i32) {
        // The weapon style is worked out again (`0x006B8D40`) by both handlers (`0x006C1808`, `0x006C1A8B`), but
        // the on-unequip of a corpse being looted skips it (`0x006C1A6F`). The appearance's part (`0x007489C0`, the
        // slot by `CAppearance::SlotOfInventorySlot` `0x007480D0`) and `CCCreature::SetAppearance`, the model rebuild's
        // other way to the style, sit in the same skipped block of `0x006C19F0`, so nothing recomputes it there.
        if kind != EVENT_UNEQUIP || !self.keeps_style_on_unequip(creature) {
            self.recompute_weapon_style(creature);
        }
        self.weapons_changed(creature);
        let mut e = EventData::new(kind);
        e.creator = creature;
        e.target = creature;
        e.objects = vec![item];
        e.ints = vec![slot, 0];
        if let Err(error) = self.run_on_object(creature, e) {
            self.log.push(format!("event {kind} of {creature}: {error}"));
        }
    }

    /// INVENTORY_ADDED or INVENTORY_REMOVED to an inventory's owner, queued: object 0 the item,
    /// int 0 0 (1 when delivered at once, which nothing here does).
    pub(crate) fn inventory_event(&mut self, kind: i32, owner: u32, item: u32) {
        // Made ammunition raises none (item +0x5D0).
        if self.is_made(item) {
            return;
        }
        for owner in self.world.inventory_recipients(owner) {
            if self.world.get(owner).is_none() {
                continue;
            }
            let mut e = EventData::new(kind);
            e.creator = owner;
            e.target = owner;
            e.objects = vec![item];
            e.ints = vec![0];
            let at = self.world.now;
            self.world.queue(Queued {
                at,
                event: e,
                script: None,
            });
        }
    }

    /// Whether an item is two-handed: its bitm_base `EquippableSlots` is exactly 1, the main hand's
    /// bit alone, with no test of `Type` (`0x00A664C0`: the column at `0x00A66440` against
    /// `0x00A66470(0)`, DAOLib dev/ITEMS.md, "Read for DAOParagonEngine #169 (items)"). A bow,
    /// crossbow, greatsword, maul and battleaxe are; a staff whose slots word is 3 is not.
    fn two_handed(&self, item: u32) -> bool {
        self.base_column(item, "EquippableSlots") == Some(1)
    }

    /// The hands' weapons as the exe reads them for a choice by weapon (the active set's main and
    /// off hand, `0x007F4EA0`, set -1, the active one: the lookup `0x00797AA0` replaces a set not
    /// below the count by the active): each as its bitm_base `Type` and
    /// whether its `EquippableSlots` is 1, the main hand's bit alone (`0x00A664C0`); none for an
    /// empty hand.
    pub(crate) fn hands(&self, creature: u32) -> (Option<(i32, bool)>, Option<(i32, bool)>) {
        let set = active_set(self.world, creature);
        let of = |slot| {
            in_slot(self.world, creature, slot, set).map(|i| {
                (
                    self.base_column(i, "Type").unwrap_or(0),
                    self.base_column(i, "EquippableSlots") == Some(1),
                )
            })
        };
        (of(SLOT_MAIN), of(SLOT_OFFHAND))
    }

    /// A creature's weapon style (`GetWeaponStyle`, `0x006A3C30`: its combat data's `+0x5C`),
    /// read in the exe by lib-agent-2 (2026-10-18, lib-agent-2-wstyle.md): chosen only for a
    /// creature whose apr_base `CombatModelTree` contains "combat_humanoid" (the gate `0x006A25A0`
    /// to `0x0069F030`), else 0; then the chooser `0x007C3500` from the main hand, then the off hand
    /// (bitm_base `Type`; `WeaponWield` is not read), the record's id mapped by `0x007C3600`:
    /// - main empty, or its Type not 2 (a bow, a staff, ...): the default record, 0;
    /// - main Type 2 with EquippableSlots 1 (two-handed): TW, 3, the off hand not looked at;
    /// - main Type 2 one-handed: off empty OW, 1; off a shield (3) WS, 1; off Type 2 DW, 2; any
    ///   other off hand the default, 0.
    ///
    /// This reads the stored field (`0x006A3C30`: `creature+0xC60`, `+0x5C`); [`Self::recompute_weapon_style`]
    /// writes it at the exe's three call points. A corpse's unequip does not recompute it when the creature is dead
    /// and has a body bag (`+0x790`) with loot (`0x006A90D0`) or a non-empty inventory (`+0x678`) (`0x006AB100`,
    /// `0x006C1A6F`).
    pub(crate) fn weapon_style(&self, creature: u32) -> i32 {
        let Some(o) = self.world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
            return 0;
        };
        o.state.get(WEAPON_STYLE).copied().unwrap_or(0)
    }

    /// `0x006B8D40`: the weapon style chosen again and stored (`0x007C3600`) when it differs. Its callers are three
    /// (DAOLib dev/ITEMS.md, "When it is recomputed"): `0x006BE1F8` (the animation player's setup, `0x006BDC70`, see
    /// [`Self::appearance_changed`]), the on-equip (`0x006C1808`) and the on-unequip (`0x006C1A8B`, not for a corpse
    /// being looted). A creature whose appearance fails the gate keeps what it had. There is no other writer and no
    /// per-frame recompute.
    pub(crate) fn recompute_weapon_style(&mut self, creature: u32) {
        let Some(o) = self.world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
            return;
        };
        let humanoid = self
            .data
            .and_then(|d| d.m2da_string(TABLE_APPEARANCE, "CombatModelTree", o.appearance, ""))
            .is_some_and(|tree| tree.contains("combat_humanoid"));
        if !humanoid {
            return;
        }
        let style = match self.hands(creature) {
            (Some((TYPE_MELEE, true)), _) => 3,
            (Some((TYPE_MELEE, false)), None | Some((TYPE_SHIELD, _))) => 1,
            (Some((TYPE_MELEE, false)), Some((TYPE_MELEE, _))) => 2,
            _ => 0,
        };
        if let Some(o) = self.world.get_mut(creature) {
            o.state.insert(WEAPON_STYLE, style);
        }
    }

    /// Every change of a creature's appearance: `SetAppearanceType`, gender, race, heraldry, `SetItemMaterialType` and
    /// `LoadAppearance` go through `CCCreature::SetAppearance` (`0x006C1400`), which sets up the animation player
    /// again (`0x006BDC70`, at `0x006C16B8`), and that recomputes the style (`0x006BE1F8`, ITEMS.md:578). The setup's
    /// other caller, `0x006C04C0` (at `0x006C056F`), is the model's load-finished callback (`0x006C13B0`, set at
    /// `0x006BDD8E`): Paragon has no deferred model load, so it has no counterpart here. It is the one recompute.
    pub(crate) fn appearance_changed(&mut self, creature: u32) {
        self.recompute_weapon_style(creature);
    }

    /// `0x006AB100` (the corpse test of the on-unequip `0x006C19F0`, whose weapon-style recompute
    /// `0x006B8D40` it skips): the creature is dead (vtable `+0x1D0`, `IsDead` `0x006A3660`: health at
    /// or below 0, DAOLib dev/COMBAT.md), its body bag (`+0x790`) is a placeable whose vtable `+0x100(0)`
    /// answers non-zero, and either the creature has loot (`0x006A90D0`, whose item test `0x006A4440` is
    /// the item's byte +0x4B0, bDroppable: see `has_loot`) or the bag's inventory (`+0x678`) has items.
    /// The `+0x100` (`CCPlaceable` `0x0074C720`) is column 0 of the bag's state (+0x658) in its state
    /// controller (+0x654, `0x00A3BAE0`), 0 with no controller, and 0 for a 4 when +0x2C4 is set; that a
    /// body bag's answers non-zero is [I]: it is taken as so.
    fn keeps_style_on_unequip(&self, creature: u32) -> bool {
        if !self.world.creature_dead(creature) {
            return false;
        }
        let bag = crate::combat::body_bag(self.world, creature);
        let Some(b) = self.world.get(bag).filter(|b| b.kind == ObjectType::Placeable) else {
            return false;
        };
        self.world
            .get(creature)
            .is_some_and(|o| crate::combat::has_loot(self.world, o))
            || !b.inventory.is_empty()
    }

    /// `CCCreature::Equip`: an item into a slot of a weapon set (255 lets the item choose: its
    /// first EquippableSlots slot free, else its first; -1 the active set). What the slot held
    /// goes to the inventory; a two-hander clears the other hand; a melee weapon, shield or staff
    /// clears the set's ammunition. In the active set the item's stats go on and EQUIP runs at
    /// once; in another set it waits there, with no stats and no EQUIP: the Equipment add callback
    /// (`0x00797D10`) runs the creature's on-equip for the active set alone, and only stores the
    /// item's location otherwise (DAOLib dev/ITEMS.md, "Read for DAOParagonEngine #169 (items)").
    /// A set of -1 (or any not below the set count) is the active one (`0x00797AA0`).
    /// False where the creature or the item is not, or the slot does not take the item.
    pub(crate) fn equip(&mut self, creature: u32, item: u32, slot: i32, set: i32) -> bool {
        if self.world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) || self.item(item).is_none() {
            return false;
        }
        let mask = self.base_column(item, "EquippableSlots");
        let kind = self.base_column(item, "Type").unwrap_or(0);
        let active = active_set(self.world, creature);
        let set = if set < 0 { active } else { set };
        let slot = if slot == SLOT_INVALID {
            let slots: Vec<i32> = (0..32).filter(|s| mask.unwrap_or(0) & (1 << s) != 0).collect();
            let free = slots.iter().find(|s| in_slot(self.world, creature, **s, set).is_none());
            match free.or(slots.first()) {
                Some(s) => *s,
                None => return false,
            }
        } else {
            // Where bitm_base is not at hand, any slot takes it.
            if mask.is_some_and(|m| !(0..32).contains(&slot) || m & (1 << slot) == 0) {
                return false;
            }
            slot
        };
        if in_slot(self.world, creature, slot, set) == Some(item) {
            return true;
        }
        let (from, was) = self.detach(item);
        if let Some(s) = was {
            self.equip_event(EVENT_UNEQUIP, from, item, s);
        }
        if let Some(old) = in_slot(self.world, creature, slot, set) {
            self.unequip_in(old, false);
        }
        let main = in_slot(self.world, creature, SLOT_MAIN, set);
        let off = in_slot(self.world, creature, SLOT_OFFHAND, set);
        if slot == SLOT_MAIN
            && self.two_handed(item)
            && let Some(off) = off
        {
            self.unequip_in(off, false);
        }
        if slot == SLOT_OFFHAND
            && let Some(main) = main.filter(|m| self.two_handed(*m))
        {
            self.unequip_in(main, false);
        }
        if matches!(kind, TYPE_MELEE | TYPE_SHIELD | TYPE_STAFF)
            && slot != SLOT_RANGEDAMMO
            && let Some(ammo) = in_slot(self.world, creature, SLOT_RANGEDAMMO, set)
        {
            self.unequip_in(ammo, false);
        }
        // Ammunition the main hand does not shoot clears the hands (read in outline).
        if kind == TYPE_AMMO {
            let base = self.item(item).map_or(0, |i| i.base_item);
            let shoots = main.and_then(|m| self.base_column(m, "Ammo")).unwrap_or(0);
            if shoots == 0 || shoots != base {
                for hand in [SLOT_MAIN, SLOT_OFFHAND] {
                    if let Some(h) = in_slot(self.world, creature, hand, set) {
                        self.unequip_in(h, false);
                    }
                }
            }
        }
        let in_active = set == active || !WEAPON_SLOTS.contains(&slot);
        let Some(o) = self.world.get_mut(creature) else {
            return false;
        };
        if in_active {
            o.equipped.insert(slot, item);
        } else {
            o.weapon_sets.insert((set, slot), item);
        }
        let (area, position) = (o.area, o.position);
        if let Some(o) = self.world.get_mut(item) {
            o.area = area;
            o.position = position;
            if let Some(i) = &mut o.item {
                i.owner = creature;
            }
        }
        if in_active {
            self.add_stats(creature, item);
            // Outside the weapons' slots the item's effect record is replayed (holder slot 5, 0x007A17D0 at 0x006C1859),
            // before the stats' recompute and EQUIP (effect_access.md, AddItemVisualEffect). The weapons' replay is
            // 0x006A0F10, whose trigger was not read [I]; the host draws a wielded weapon's record as it is.
            if !WEAPON_SLOTS.contains(&slot) {
                self.replay_item_effects(item);
            }
            self.equip_event(EVENT_EQUIP, creature, item, slot);
        }
        // The add to the equipment makes ammunition for a launcher (Equipment slot 21, 0x00797D10).
        if self.base_column(item, "Ammo").unwrap_or(0) != 0 {
            self.default_ammo(creature, set);
        }
        true
    }

    /// `CCCreature::Unequip` (0x006B7690): an equipped item out of its slot into its wearer's inventory, its
    /// stats off and UNEQUIP run at once. Made ammunition is destroyed instead (`0x006A5CD0`), and real ammunition
    /// taken off has ammunition made in its place from the main hand's `Ammo`. False where it is not equipped.
    pub(crate) fn unequip(&mut self, item: u32) -> bool {
        self.unequip_in(item, true)
    }

    /// [`Self::unequip`], with whether real ammunition leaves ammunition made behind (an equip's own clearing of a slot
    /// does not: the slot is about to be filled).
    fn unequip_in(&mut self, item: u32, make: bool) -> bool {
        let owner = self.item(item).map_or(OBJECT_INVALID, |i| i.owner);
        let Some(set) = self.set_of(owner, item) else {
            return false;
        };
        if self.is_made(item) {
            self.remove_and_destroy(item);
            return true;
        }
        let ammo = self.base_column(item, "Type") == Some(TYPE_AMMO);
        let (owner, slot) = self.detach(item);
        self.put_in(owner, item);
        if let Some(slot) = slot {
            self.equip_event(EVENT_UNEQUIP, owner, item, slot);
        }
        if ammo && make {
            self.default_ammo(owner, set);
        }
        true
    }

    /// Switches a creature's weapon set (`Equipment::SwitchToSet` `0x007977D0`, DAOLib dev/ITEMS.md, "Read for
    /// DAOParagonEngine #169 (items)"). Phase 1: each slot of the old set, the active set still, is taken out of its
    /// slot into the set's own storage, so the Equipment remove callback runs the on-unequip for each item: its stats
    /// off and an UNEQUIP event. Phase 2: each item stored in the new set is equipped (`CCCreature::Equip`
    /// `0x006BC7F0`, `0x007979C5`-`0x007979E4`) with the set the storage's iterator gives, which is -1
    /// (`SlotItemIteratorImpl` `0x007F4E70` writes the key `{0, 0, slot, -1, -1, -1}`), so the Equipment add callback
    /// (`0x00797D10`) takes it for the active set, still the old one, and runs the on-equip (`0x006C16E0`): stats on,
    /// the weapon style (`0x006B8D40`) and EQUIP. Only then is the active-set attribute set (`0x00797A6B`), so an EQUIP
    /// handler still reads the old set as active.
    pub(crate) fn switch_weapon_set(&mut self, creature: u32, next: i32) {
        let now = active_set(self.world, creature);
        if now == next || self.world.get(creature).is_none() {
            return;
        }
        for slot in WEAPON_SLOTS {
            let Some(item) = self.world.get_mut(creature).and_then(|o| o.equipped.remove(&slot)) else {
                continue;
            };
            self.remove_stats(creature, item);
            if let Some(o) = self.world.get_mut(creature) {
                o.weapon_sets.insert((now, slot), item);
            }
            self.equip_event(EVENT_UNEQUIP, creature, item, slot);
        }
        for slot in WEAPON_SLOTS {
            let Some(item) = self
                .world
                .get_mut(creature)
                .and_then(|o| o.weapon_sets.remove(&(next, slot)))
            else {
                continue;
            };
            if let Some(o) = self.world.get_mut(creature) {
                o.equipped.insert(slot, item);
            }
            self.add_stats(creature, item);
            self.equip_event(EVENT_EQUIP, creature, item, slot);
        }
        if let Some(o) = self.world.get_mut(creature) {
            o.state.insert("weapon_set", next);
        }
        self.weapons_changed(creature);
    }

    /// `GetItemInEquipSlot`: for the main hand a natural weapon (BITE) first; an item being
    /// destroyed is none.
    pub(crate) fn item_in_equip_slot(&self, creature: u32, slot: i32, set: i32) -> u32 {
        let bite = (slot == SLOT_MAIN)
            .then(|| {
                self.world
                    .get(creature)
                    .and_then(|o| o.equipped.get(&SLOT_BITE).copied())
            })
            .flatten();
        bite.or_else(|| in_slot(self.world, creature, slot, set))
            .filter(|i| self.world.get(*i).is_some_and(|o| o.destroy_at.is_none()))
            .unwrap_or(OBJECT_INVALID)
    }

    /// An item out of whoever holds it, not destroyed: `ScriptBackend::ForScript_RemoveItem(item,
    /// -1)`'s take (0x00762100) as `DestroyObject` with no delay makes it (objects.rs), UNEQUIP
    /// where it was equipped and INVENTORY_REMOVED to the holder, as `remove_item` sends them.
    pub(crate) fn take_item(&mut self, item: u32) {
        let (owner, slot) = self.detach(item);
        if owner == OBJECT_INVALID {
            return;
        }
        if let Some(slot) = slot {
            self.equip_event(EVENT_UNEQUIP, owner, item, slot);
        }
        self.inventory_event(EVENT_INVENTORY_REMOVED, owner, item);
    }

    /// An item out of whoever holds it (UNEQUIP where it was equipped) and destroyed.
    pub(crate) fn remove_and_destroy(&mut self, item: u32) {
        let (owner, slot) = self.detach(item);
        if let Some(slot) = slot {
            self.equip_event(EVENT_UNEQUIP, owner, item, slot);
        }
        self.world.destroy(item);
    }

    /// A placeable's template `ItemList` made into its inventory: each entry's item as made from its
    /// `.uti`, with the entry's StackSize, Droppable and Stealable over it. Nothing is cleared first (the
    /// list loader only appends), and no INVENTORY_ADDED is raised, as for a creature's backpack.
    pub(crate) fn load_placeable_items(&mut self, placeable: u32, template: &str) {
        let template = template.to_ascii_lowercase();
        let template = template.strip_suffix(".utp").unwrap_or(&template);
        if self
            .world
            .get(placeable)
            .is_none_or(|o| o.kind != ObjectType::Placeable)
        {
            return;
        }
        for entry in self.data.map_or_else(Vec::new, |d| d.placeable_items(template)) {
            let Some(item) = self.make_item(&entry.resref) else {
                self.log.push(format!("{template}: no item {}", entry.resref));
                continue;
            };
            if let Some(i) = self.item_mut(item) {
                i.stack = entry.stack.max(1);
                i.droppable = entry.droppable;
                i.stealable = entry.stealable;
            }
            self.put_in(placeable, item);
        }
    }

    /// `LoadItemsFromTemplate`: the creature's equipped items destroyed; with `replace`, its
    /// backpack too and the template's ItemList loaded into it; then each Equip_ItemList entry
    /// made and equipped in its slot and set, into the backpack where the slot does not take it.
    pub(crate) fn load_items_from_template(&mut self, creature: u32, template: &str, replace: bool) {
        let template = template.to_ascii_lowercase();
        let template = template.strip_suffix(".utc").unwrap_or(&template);
        if self.world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
            return;
        }
        let Some(items) = self.data.and_then(|d| d.creature_items(template)) else {
            self.log.push(format!("LoadItemsFromTemplate: no template {template}"));
            return;
        };
        let held: Vec<u32> = self.world.get(creature).map_or_else(Vec::new, |o| {
            o.equipped.values().chain(o.weapon_sets.values()).copied().collect()
        });
        for item in held {
            self.remove_and_destroy(item);
        }
        if replace {
            // For a member of the party the creature's backpack is the party's: the exe destroys the
            // list at creature+0xBF0, which for a pool member is the shared Inventory (DAOLib
            // dev/ITEMS.md:14 with :124 and :222; "Read for DAOParagonEngine #169 (items)").
            let backpack = self.world.backpack(creature).to_vec();
            for item in backpack {
                self.remove_and_destroy(item);
            }
        }
        let made = |f: &mut Self, entry: &TemplateItem| {
            let item = f.make_item(&entry.resref);
            match item.and_then(|i| f.item_mut(i)) {
                Some(i) => {
                    i.stack = entry.stack.max(1);
                    i.droppable = entry.droppable;
                    i.stealable = entry.stealable;
                }
                None => f.log.push(format!("{template}: no item {}", entry.resref)),
            }
            item
        };
        for entry in &items.equipped {
            if let Some(item) = made(self, entry)
                && !self.equip(creature, item, entry.slot, entry.set)
            {
                self.put_in(creature, item);
            }
        }
        if replace {
            for entry in &items.backpack {
                if let Some(item) = made(self, entry) {
                    // The list loader adds through `Backpack::Add` (0x00762240), which merges an item onto a stack
                    // that takes it: a template's three poultices are one stack of three.
                    if let Some(onto) = self.stack_for(creature, item) {
                        let more = self.item(item).map_or(0, |i| i.stack);
                        if let Some(i) = self.item_mut(onto) {
                            i.stack += more;
                        }
                        self.world.destroy(item);
                    } else {
                        self.put_in(creature, item);
                    }
                }
            }
        }
    }

    /// `CreateItemOnObject`: the items made into the target's inventory (a creature, placeable or
    /// store): a stackable one split by its maximum stack, an unstackable one as that many items;
    /// each tagged if a tag is given, and droppable as asked; each added as loot is (`add_item`), INVENTORY_ADDED
    /// queued for each placed one (copper onto the party becomes money, no item). The first item's id, or none.
    pub(crate) fn create_items(&mut self, resref: &str, target: u32, count: i32, tag: &str, droppable: bool) -> u32 {
        let holds = self
            .world
            .get(target)
            .is_some_and(|o| matches!(o.kind, ObjectType::Creature | ObjectType::Placeable | ObjectType::Store));
        if count <= 0 || !holds {
            return OBJECT_INVALID;
        }
        let Some(first) = self.make_item(resref) else {
            return OBJECT_INVALID;
        };
        let most = self.base_column(first, "StackSize").unwrap_or(1).max(1);
        let stacks: Vec<i32> = if most > 1 {
            let mut s = vec![most; (count / most) as usize];
            if count % most != 0 {
                s.push(count % most);
            }
            s
        } else {
            vec![1; count as usize]
        };
        for (n, stack) in stacks.into_iter().enumerate() {
            let item = if n == 0 { Some(first) } else { self.make_item(resref) };
            let Some(item) = item else { continue };
            if let Some(o) = self.world.get_mut(item) {
                if !tag.is_empty() {
                    o.tag = tag.to_owned();
                }
                if let Some(i) = &mut o.item {
                    i.stack = stack;
                    i.droppable = droppable;
                }
            }
            // Its tag given as it is made: registered under it (World::by_tag).
            if !tag.is_empty() {
                self.world.register(item);
            }
            // One by one through the same add as loot (0x007634B0 -> 0x00762D60 -> 0x00762C40 -> `Inventory::Add`
            // 0x00740950; DAOLib dev/ITEMS.md "Copper made by it"): copper onto a pool member goes whole to the
            // party's money, the item deleted and no INVENTORY_ADDED raised; the others are placed (or merged) and
            // INVENTORY_ADDED is queued. The flag 0x10 skips `CanAdd`, so no capacity test.
            self.add_item(item, target, false);
        }
        // The id the handler reads after the add (0x0067385E): for copper a freed item's, [I] its old id.
        first
    }

    /// The items an object holds: equipped (each weapon set's) and in its backpack, by
    /// `GET_ITEMS_OPTION_*`.
    fn held(&self, o: u32, option: i32) -> Vec<u32> {
        let Some(object) = self.world.get(o) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        if option != OPTION_BACKPACK {
            items.extend(object.equipped.values().chain(object.weapon_sets.values()));
        }
        if option != OPTION_EQUIPPED {
            items.extend(self.world.backpack(o));
        }
        items
    }

    fn held_by_tag(&self, o: u32, tag: &str) -> Vec<u32> {
        self.held_by_tag_in(o, tag, 1)
    }

    /// The items with a tag an object holds, by `GET_ITEMS_OPTION_*`.
    fn held_by_tag_in(&self, o: u32, tag: &str, option: i32) -> Vec<u32> {
        self.held(o, option)
            .into_iter()
            .filter(|i| self.world.get(*i).is_some_and(|i| i.tag.eq_ignore_ascii_case(tag)))
            .collect()
    }

    fn is_placeable(&self, o: u32) -> bool {
        self.world.get(o).is_some_and(|o| o.kind == ObjectType::Placeable)
    }

    /// `CCObject::SetObjectInteractive(placeable, 1)`, as the stores do.
    fn set_interactive(&mut self, o: u32) {
        if let Some(o) = self.world.get_mut(o) {
            o.state.insert("interactive", 1);
        }
    }

    /// A placeable's items noted (`STORED_FOR`) as stored for `owner`.
    fn stored_in(&self, chest: u32, owner: i32) -> Vec<u32> {
        self.held(chest, OPTION_BACKPACK)
            .into_iter()
            .filter(|&i| {
                self.world
                    .get(i)
                    .is_some_and(|o| o.state.get(STORED_FOR) == Some(&owner))
            })
            .collect()
    }

    /// Takes `n` of an item from its holder and destroys what was taken (`RemoveItem`, 0x0066C400
    /// and the take 0x00762100: DAOLib dev/script_commands/inventory.md): 0 < n < its stack splits
    /// that many off as a copy (`split_off`, 0x00759740), which is taken (its holder's owner told: INVENTORY_REMOVED of the
    /// copy, as for a whole item, the common "taking" of inventory.md) and destroyed; any other n (-1, 0, -2, its stack or
    /// more) takes the whole item, which leaves its holder (INVENTORY_REMOVED queued) and is destroyed. Nothing for an
    /// item being destroyed. Answers how many were removed.
    pub(crate) fn remove_item(&mut self, item: u32, n: i32) -> i32 {
        let Some(stack) = self.item(item).map(|i| i.stack) else {
            return 0;
        };
        if self.world.get(item).is_some_and(|o| o.destroy_at.is_some()) {
            return 0;
        }
        if n > 0 && n < stack {
            let owner = self.item(item).map_or(OBJECT_INVALID, |i| i.owner);
            if let Some(copy) = self.split_off(item, n) {
                self.remove_and_destroy(copy);
                self.inventory_event(EVENT_INVENTORY_REMOVED, owner, copy);
            }
            return n;
        }
        let owner = self.item(item).map_or(OBJECT_INVALID, |i| i.owner);
        self.remove_and_destroy(item);
        self.inventory_event(EVENT_INVENTORY_REMOVED, owner, item);
        stack
    }

    /// `n` of an item as an item of its own (`0x00759740`, the copy the holder's `Backpack::Remove` 0x007619E0 splits off
    /// a stack, its only caller 0x00761AAE; DAOLib dev/script_commands/stores.md, "The split"): an item whose infinite
    /// flag (+0x650) is set gives ONE copy of size `n`, not clamped to the base item's StackSize and not chunked, the
    /// original left untouched; otherwise only for 0 < n < the stack a copy is made and the original's stack lowered by
    /// `n`, else None (the caller takes the whole item). The copy (0x007589D0) keeps the tag, names, droppable and
    /// stealable, base item, material, value, trade state, script variables, abilities, property lists and the infinite
    /// flag (the buy clears it), but not the wearer or the being-destroyed flag. The copy is put where the original is,
    /// silently, for the caller to move on.
    pub(crate) fn split_off(&mut self, item: u32, n: i32) -> Option<u32> {
        let o = self.world.get(item)?;
        let mut data = o.item.clone()?;
        let keep = data.props.infinite;
        if !keep && !(0 < n && n < data.stack) {
            return None;
        }
        let (tag, resref, script, locals, strings) = (
            o.tag.clone(),
            o.resref.clone(),
            o.script.clone(),
            o.locals.clone(),
            o.strings.clone(),
        );
        let trade = o.state.get(crate::store::TRADE).copied();
        let holder = data.owner;
        data.stack = n;
        data.owner = OBJECT_INVALID;
        data.applied.clear();
        let id = self
            .world
            .add(ObjectType::Item, &tag, &resref, OBJECT_INVALID, [0.0; 3]);
        let c = self.world.get_mut(id)?;
        c.item = Some(data);
        c.script = script;
        c.locals = locals;
        c.strings = strings;
        if let Some(t) = trade {
            c.state.insert(crate::store::TRADE, t);
        }
        if !keep && let Some(i) = self.item_mut(item) {
            i.stack -= n;
        }
        if self.world.get(holder).is_some() {
            self.put_in(holder, id);
        }
        Some(id)
    }

    /// An item from one object's inventory into another's (out of its slot if equipped).
    fn move_item(&mut self, item: u32, to: u32) {
        if self.world.get(to).is_none() {
            return;
        }
        // Already in the inventory it goes to (the party's, for two members): the exe's check is
        // `item+0x4E8 == destination` (`0x00762990`), then the location's slot +0x20 with the item's key there
        // (`0x00761340`: slot +0x50 of the item) and the key asked, which `MoveItem`'s `0x00762C40` made by the same
        // `0x00761340`: a Backpack's +0x20 (`Inventory` `0x0073F5C0` forwarding to `ListItemLocation` `0x007CA5C0`)
        // answers the keys' first words equal, so the move ends there (`0x00762A86`): no remove, no add, no event.
        if self.item(item).is_some_and(|i| i.owner == self.world.pack_of(to)) {
            return;
        }
        let (from, slot) = self.detach(item);
        self.put_in(to, item);
        if let Some(slot) = slot {
            self.equip_event(EVENT_UNEQUIP, from, item, slot);
        }
        self.inventory_event(EVENT_INVENTORY_REMOVED, from, item);
        self.inventory_event(EVENT_INVENTORY_ADDED, to, item);
    }

    /// `SetItemMaterialType`: on a wearer, the old material's stats off and the new one's on.
    fn set_material(&mut self, item: u32, material: i32) {
        let owner = self.item(item).map_or(OBJECT_INVALID, |i| i.owner);
        let worn = self
            .world
            .get(owner)
            .is_some_and(|o| o.equipped.values().any(|i| *i == item));
        if worn {
            self.remove_stats(owner, item);
        }
        if let Some(i) = self.item_mut(item) {
            i.material = material;
        }
        if worn {
            self.add_stats(owner, item);
            // 0x00756540 step 4: the model's part reloaded (`0x006C1400`) when the slot maps to an appearance slot
            // (`0x007480D0`, unread: any worn item is taken as one).
            self.appearance_changed(owner);
        }
        // 0x00756540 step 5: the rune slots sized to the new count (runes.rs).
        self.fit_runes(item);
    }

    pub(crate) fn item_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            780 => {
                let item = m.pop_object()?;
                let vfx = m.pop_int()?;
                self.add_item_visual_effect(item, vfx);
                return Ok(());
            }
            303 | 304 | 784 | 316 => {
                return self.item_property_function(m, command);
            }
            782 | 783 => {
                let item = m.pop_object()?;
                let id = if command == 782 { Some(m.pop_int()?) } else { None };
                self.remove_item_visual_effects(item, id);
                return Ok(());
            }
            _ => {}
        }
        if GETTERS.contains(&command) {
            let item = m.pop_object()?;
            let v = if command == 299 || command == 300 {
                // GetMaxItemStackSize, GetItemStackSize (0x0066A810, DAOLib
                // dev/script_commands/items.md): for an item that stacks its StackSize or its
                // stack, else 1 (runes, an item being destroyed); 0 for no item.
                match self.item(item) {
                    None => 0,
                    Some(_) if !self.stacks(item) => 1,
                    Some(i) if command == 300 => i.stack,
                    Some(_) => self.max_stack(item),
                }
            } else if command == 358 {
                let o = self.item(item).map(|i| i.owner);
                o.and_then(|o| self.world.get(o))
                    .and_then(|o| o.equipped.iter().find(|(_, i)| **i == item).map(|(s, _)| *s))
                    .unwrap_or(if self.item(item).is_some() { SLOT_INVALID } else { 0 })
            } else {
                self.item(item).map_or(0, |i| match command {
                    135 => i.base_item,
                    378 => i.indestructible.into(),
                    136 => i.material,
                    // GetItemValue: the template's Cost (what material and properties add is not
                    // read).
                    291 => i.value,
                    368 => i.unique.into(),
                    641 => i.stealable.into(),
                    190 => i.ability,
                    369 => i.material_progress,
                    295 => i.droppable.into(),
                    171 => i.heraldry,
                    376 => i.irremovable.into(),
                    _ => i.damaged.into(),
                })
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if SETTERS.contains(&command) {
            let item = m.pop_object()?;
            let v = m.pop_int()?;
            if command == 137 {
                self.set_material(item, v);
            } else if command == 301 {
                // SetItemStackSize (0x0066A8A0, items.md): an item that stacks alone; the size
                // at most its StackSize and at least 0 (not 1, as script.ldf says); asked 0 or less,
                // the item is then destroyed, out of its holder.
                if self.stacks(item) {
                    let most = self.max_stack(item);
                    if let Some(i) = self.item_mut(item) {
                        i.stack = v.clamp(0, most);
                    }
                    if v <= 0 {
                        self.remove_and_destroy(item);
                    }
                }
            } else if command == 172 {
                // SetItemHeraldry (DAOLib dev/script_commands/bio_appearance.md): the low byte stored (item +0x46C),
                // then, for a worn item, the model's part reloaded (`0x006C1400`).
                let owner = self.item(item).map_or(OBJECT_INVALID, |i| i.owner);
                if let Some(i) = self.item_mut(item) {
                    i.heraldry = v & 0xFF;
                }
                let worn = self
                    .world
                    .get(owner)
                    .is_some_and(|o| o.equipped.values().any(|i| *i == item));
                if worn {
                    self.appearance_changed(owner);
                }
            } else if let Some(i) = self.item_mut(item) {
                match command {
                    296 => i.droppable = v != 0,
                    375 => i.irremovable = v != 0,
                    377 => i.indestructible = v != 0,
                    _ => i.damaged = v != 0,
                }
            }
            return Ok(());
        }
        // A store's values (DAOLib dev/script_commands/stores.md): kept on a store object alone
        // (the exe's cast slot 20); for anything else a getter answers its default and a setter
        // does nothing.
        if matches!(command, 449 | 452 | 313) {
            let store = m.pop_object()?;
            let d = self.world.get(store).and_then(|o| o.store.as_ref());
            let v = if command == 449 {
                // SetStoreMoney is registered with GetStoreMoney's handler (0x0065A980): it pops
                // the store, pushes its money and returns, nMoney never popped and nothing set.
                // The script's stack is then two cells off what its compiler expected, as in the
                // exe (whose VM does not check the depth). No shipped script calls it.
                d.map_or(-1, |d| d.gold)
            } else {
                // GetStoreMarkUp and GetStoreMarkDown share one handler (0x0065AB50) that pushes
                // the store's MaxBuyPrice (+0x478), not its mark-up or mark-down; 100 for no store.
                // No shipped script calls either.
                d.map_or(100, |d| d.max_buy_price)
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if matches!(command, 448 | 450) {
            let store = m.pop_object()?;
            let d = self.world.get(store).and_then(|o| o.store.as_ref());
            m.push(Value::Int(
                d.map_or(-1, |d| if command == 448 { d.gold } else { d.max_buy_price }),
            ));
            return Ok(());
        }
        if matches!(command, 451 | 453 | 314) {
            // SetStoreMaxBuyPrice, SetStoreMarkUp, SetStoreMarkDown: the int as given, no clamp;
            // the prices it enters are store.rs's.
            let store = m.pop_object()?;
            let v = m.pop_int()?;
            if let Some(d) = self.world.get_mut(store).and_then(|o| o.store.as_mut()) {
                match command {
                    451 => d.max_buy_price = v,
                    453 => d.markup = v,
                    _ => d.markdown = v,
                }
            }
            return Ok(());
        }
        match command {
            404 => {
                // GetMaxInventorySize (0x0066C2A0, inventory.md): the backpack's size, the party's for a
                // pool member, for OBJECT_INVALID (the player) or a creature; -1 for anything else.
                let o = m.pop_object()?;
                let o = if o == OBJECT_INVALID { self.world.hero() } else { o };
                let creature = self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature);
                m.push(Value::Int(if creature { self.world.max_slots(o) } else { -1 }));
            }
            405 => {
                // SetMaxInventorySize (0x007CA4F0): 1 to 125; OBJECT_INVALID the player, anything
                // not a creature nothing. Nothing is dropped when the size falls below the count.
                let size = m.pop_int()?;
                let o = m.pop_object()?;
                let o = if o == OBJECT_INVALID { self.world.hero() } else { o };
                if self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature) {
                    let pack = self.world.pack_of(o);
                    if let Some(p) = self.world.get_mut(pack) {
                        p.state.insert(crate::world::MAX_SLOTS, size.clamp(1, MAX_INVENTORY));
                    }
                }
            }
            ITEMS_IN_INVENTORY => {
                let o = m.pop_object()?;
                let option = m.pop_int()?;
                let base = m.pop_int()?;
                let tag = m.pop_string()?;
                let no_plot = m.pop_int()? != 0;
                let items = self
                    .held(o, option)
                    .into_iter()
                    .filter(|i| {
                        let Some(object) = self.world.get(*i) else {
                            return false;
                        };
                        let data = object.item.as_ref();
                        (base == 0 || data.is_some_and(|d| d.base_item == base))
                            && (tag.is_empty() || object.tag.eq_ignore_ascii_case(&tag))
                            && !(no_plot && data.is_some_and(|d| d.plot))
                    })
                    .map(Value::Object)
                    .collect();
                m.push(Value::Array(0x43, items));
            }
            392 => {
                let creature = m.pop_object()?;
                let item = m.pop_object()?;
                let slot = m.pop_int()?;
                let set = m.pop_int()?;
                let done = self.equip(creature, item, slot, set);
                m.push(Value::Int(done.into()));
            }
            393 => {
                let creature = m.pop_object()?;
                let item = m.pop_object()?;
                let done = self.item(item).is_some_and(|i| i.owner == creature) && self.unequip(item);
                m.push(Value::Int(done.into()));
            }
            212 => {
                let resref = m.pop_string()?;
                let target = m.pop_object()?;
                let count = m.pop_int()?;
                let tag = m.pop_string()?;
                let suppress = m.pop_int()? != 0;
                let droppable = m.pop_int()? != 0;
                // The global inventory flags 0x10, or 0x14 with bSuppressNotification, around the adds (0x00673630,
                // DAOLib dev/ITEMS.md): 0x4 keeps the party's "Items received" alert back (OnItemAdded 0x006313A0).
                let flags = self.world.inventory_flags;
                self.world.inventory_flags |= if suppress { 0x14 } else { 0x10 };
                let first = self.create_items(&resref, target, count, &tag, droppable);
                self.world.inventory_flags = flags;
                m.push(Value::Object(first));
            }
            340 => {
                let creature = m.pop_object()?;
                let template = m.pop_string()?;
                let replace = m.pop_int()? != 0;
                self.load_items_from_template(creature, &template, replace);
            }
            403 => {
                let item = m.pop_object()?;
                let n = m.pop_int()?;
                self.remove_item(item, n);
            }
            379 => {
                // RemoveItemsByTag (0x006660C0, inventory.md): the backpack's first; the
                // equipment's only for an n given (not -1) the backpack did not fill. Each taken
                // as RemoveItem takes it.
                let o = m.pop_object()?;
                let tag = m.pop_string()?;
                let mut n = m.pop_int()?;
                let all = n < 0;
                let backpack = self.held_by_tag_in(o, &tag, OPTION_BACKPACK);
                let equipment = self.held_by_tag_in(o, &tag, OPTION_EQUIPPED);
                for (item, worn) in backpack
                    .into_iter()
                    .map(|i| (i, false))
                    .chain(equipment.into_iter().map(|i| (i, true)))
                {
                    if n == 0 || (worn && all) {
                        break;
                    }
                    let removed = self.remove_item(item, n);
                    if n > 0 {
                        n -= removed;
                    }
                }
            }
            380 => {
                // CountItemsByTag (0x00666210, inventory.md): a stack counts its size where the
                // item stacks, else 1; a creature's backpack and equipment.
                let o = m.pop_object()?;
                let tag = m.pop_string()?;
                let count = self.held_by_tag(o, &tag).into_iter().map(|i| self.count_of(i)).sum();
                m.push(Value::Int(count));
            }
            675 => {
                // GetItemPossessedBy (0x0065CBA0, inventory.md): the first in the backpack, else in
                // the equipment.
                let o = m.pop_object()?;
                let tag = m.pop_string()?;
                let first = self
                    .held_by_tag_in(o, &tag, OPTION_BACKPACK)
                    .into_iter()
                    .chain(self.held_by_tag_in(o, &tag, OPTION_EQUIPPED))
                    .next();
                m.push(Value::Object(first.unwrap_or(OBJECT_INVALID)));
            }
            349 => {
                // MoveItem (0x007633F0, inventory.md): the source and target must be possessors and
                // the item an item; the whole stack is taken from wherever it is, the source only
                // checked to exist.
                let from = m.pop_object()?;
                let to = m.pop_object()?;
                let item = m.pop_object()?;
                if self.possessor(from) && self.possessor(to) && self.item(item).is_some() {
                    self.move_item(item, to);
                }
            }
            191 => {
                // SetItemAbilityId (0x00752D80, items.md): the item's ability. The exe pops only the
                // item and nAbilityId, leaving nPower on the stack (no shipped script calls it);
                // here nPower is popped too, so the stack stays sound. An equipped item's ability
                // is not given again: the tail call, the item's vtable +0x64 (0x005BDCF0), is a bare
                // ret (items.md).
                let item = m.pop_object()?;
                let ability = m.pop_int()?;
                m.pop_int()?;
                if let Some(i) = self.item_mut(item) {
                    i.ability = ability;
                }
            }
            345 => {
                // StorePartyInventory (0x00638D10, inventory.md): the party's backpack into a
                // placeable, each item noted as the party's; plot items, money and what is worn
                // stay. The party's backpack is the one inventory. The placeable is made interactive.
                let chest = m.pop_object()?;
                if !self.is_placeable(chest) {
                    return Ok(());
                }
                let party = self.world.party();
                let items: Vec<u32> = self
                    .held(party, OPTION_BACKPACK)
                    .into_iter()
                    .filter(|&i| self.item(i).is_some_and(|i| !i.plot))
                    .collect();
                for item in items {
                    if let Some(o) = self.world.get_mut(item) {
                        o.state.insert(STORED_FOR, party as i32);
                    }
                    self.stow(item, chest);
                }
                self.set_interactive(chest);
            }
            346 => {
                // StoreFollowerInventory (0x00638EB0, inventory.md): a follower's equipment, every
                // set's, into a placeable, each item noted with the follower, its slot and set; its
                // backpack (the party's) is left. UNEQUIP for the active set's items as they go, by the
                // Equipment remove callback (0x00797E20). The move-all (0x00762E90) gathers the items by
                // the location's iterator, the Equipment's (0x00797740, EquipmentItemIteratorImpl 0x00797510):
                // the live slots (+0x24), then set 0's and set 1's storage (+0x48, +0x68), so every set's go.
                let follower = m.pop_object()?;
                let chest = m.pop_object()?;
                if !self.is_placeable(chest) || self.world.get(follower).is_none_or(|o| o.kind != ObjectType::Creature)
                {
                    return Ok(());
                }
                let active = active_set(self.world, follower);
                let worn: Vec<(u32, i32, i32)> = self.world.get(follower).map_or(Vec::new(), |o| {
                    o.equipped
                        .iter()
                        .map(|(&s, &i)| (i, s, active))
                        .chain(o.weapon_sets.iter().map(|(&(set, s), &i)| (i, s, set)))
                        .collect()
                });
                for (item, slot, set) in worn {
                    if let Some(o) = self.world.get_mut(item) {
                        o.state.insert(STORED_FOR, follower as i32);
                        o.state.insert(STORED_SLOT, slot);
                        o.state.insert(STORED_SET, set);
                    }
                    self.stow(item, chest);
                }
                self.set_interactive(chest);
            }
            347 => {
                // RestorePartyInventory (0x00639070, inventory.md): the placeable's items noted
                // as the party's back into its backpack; what the player added,
                // or a member's stored equipment, stays.
                let chest = m.pop_object()?;
                if !self.is_placeable(chest) {
                    return Ok(());
                }
                let party = self.world.party();
                for item in self.stored_in(chest, party as i32) {
                    self.detach(item);
                    self.put_in(party, item);
                }
            }
            348 => {
                // RestoreFollowerInventory (0x00639290, inventory.md): the placeable's items noted
                // with the follower back to their slot and set; one the slot refuses stays.
                let follower = m.pop_object()?;
                let chest = m.pop_object()?;
                if !self.is_placeable(chest) || self.world.get(follower).is_none_or(|o| o.kind != ObjectType::Creature)
                {
                    return Ok(());
                }
                for item in self.stored_in(chest, follower as i32) {
                    let at = self.world.get(item).map(|o| {
                        (
                            o.state.get(STORED_SLOT).copied().unwrap_or(SLOT_INVALID),
                            o.state.get(STORED_SET).copied().unwrap_or(-1),
                        )
                    });
                    if let Some((slot, set)) = at {
                        self.equip(follower, item, slot, set);
                    }
                }
            }
            350 => {
                // MoveAllItems (0x00763570): the source's backpack only, the list at +0xBF0 (+0x678 for a
                // placeable); what is equipped is a separate location (+0xBE0) and stays.
                let from = m.pop_object()?;
                let to = m.pop_object()?;
                if from != to {
                    for item in self.held(from, OPTION_BACKPACK) {
                        self.move_item(item, to);
                    }
                }
            }
            305 => {
                let item = m.pop_object()?;
                let stat = m.pop_int()?;
                m.push(Value::Float(self.item_stat(item, stat)));
            }
            134 => {
                // GetItemAttackRating (0x0065E230, items.md): bitm_base's CombatRating at the base
                // item's row, no material or properties; 0.0 for no item.
                let item = m.pop_object()?;
                let base = self.item(item).map(|i| i.base_item);
                let v = base.and_then(|b| self.data?.m2da_float(BITM_BASE, "CombatRating", b, ""));
                m.push(Value::Float(v.unwrap_or(0.0)));
            }
            386 => {
                let creature = m.pop_object()?;
                let level = m.pop_int()?;
                self.scale_equipped_items(creature, level);
            }
            781 => {
                // GetItemVisualEffectsIDs(oTarget) (0x00673BE0, DAOLib dev/script_commands/effect_access.md): for an item
                // (0x005D5870), the ids (+0x20) of the type-4 effects in its effect record (+0x158, the list at +4), as
                // an int[]: the ids RemoveItemVisualEffect (782) takes. Not an item: empty. Read-only. The record is the
                // object's one (read 2026-10-29 by lib-agent-2: the holder's slot 2, 0x0069A0D0, gives +0x158, and the
                // apply 0x007A1920 ends in its add 0x00A64900), so an equipped item's effect and a stored one are listed
                // alike.
                let item = m.pop_object()?;
                let ids = self
                    .world
                    .get(item)
                    .filter(|o| o.item.is_some())
                    .map(|o| {
                        o.effects
                            .iter()
                            .filter(|e| e.kind == crate::effects::TYPE_VISUAL_EFFECT)
                            .map(|e| Value::Int(e.id))
                            .collect()
                    })
                    .unwrap_or_default();
                m.push(Value::Array(0x40, ids));
            }
            _ => {
                let args = arity(command).expect("listed");
                for _ in 0..args {
                    m.pop()?;
                }
                match command {
                    // GetItemSubItems: an empty object[], "no slots available to attach items"
                    // (runes are not kept yet).
                    821 => m.push(Value::Array(0x43, Vec::new())),
                    // CanUseItem: whether the creature meets all the item's requirements, not read
                    // yet, so FALSE (no shipped script calls it; the item usability event's
                    // answer, SetCanUseItem, is creature.rs's).
                    812 => m.push(Value::Int(0)),
                    c if NOTHING_YET.iter().any(|n| n.0 == c) => {}
                    _ => unreachable!("arity() lists only these"),
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn arity(command: u16) -> Option<u8> {
    if GETTERS.contains(&command) {
        return Some(1);
    }
    if SETTERS.contains(&command) {
        return Some(2);
    }
    if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
        return Some(args);
    }
    if STORE_GETTERS.contains(&command) {
        return Some(1);
    }
    if STORE_SETTERS.contains(&command) {
        return Some(2);
    }
    Some(match command {
        ITEMS_IN_INVENTORY => 5,
        392 => 4,
        393 => 2,
        212 => 6,
        340 => 3,       // LoadItemsFromTemplate
        403 => 2,       // RemoveItem
        191 => 3,       // SetItemAbilityId
        345 | 347 => 1, // StorePartyInventory, RestorePartyInventory
        346 | 348 => 2, // StoreFollowerInventory, RestoreFollowerInventory
        379 => 3,       // RemoveItemsByTag
        349 => 3,       // MoveItem
        350 => 2,       // MoveAllItems
        784 => 3,
        303 => 3, // AddItemProperty
        304 => 2, // RemoveItemProperty
        386 => 2,
        675 | 380 => 2,       // GetItemPossessedBy, CountItemsByTag
        305 | 316 => 2,       // GetItemStat, GetItemProperties
        404 => 1,             // GetMaxInventorySize
        405 => 2,             // SetMaxInventorySize
        134 | 781 | 821 => 1, // GetItemAttackRating, GetItemVisualEffectsIDs, GetItemSubItems
        812 => 2,             // CanUseItem
        _ => return None,
    })
}

/// What a save keeps of an item (issue #20), over the template's.
#[derive(Clone, Debug, Default)]
pub struct SavedItem {
    /// The id the save gave it, 0 for any.
    pub id: u32,
    pub resref: String,
    pub tag: String,
    pub stack: i32,
    pub droppable: bool,
    pub damaged: bool,
    pub irremovable: bool,
    pub indestructible: bool,
    pub stealable: bool,
    pub plot: bool,
    pub material: i32,
    pub ability: i32,
    pub value: i32,
    pub locals: Locals,
    pub props: ItemProps,
    /// The item's effect record as saved (SavegameEffectList, #318), put back unapplied.
    pub effects: Vec<crate::effects::EffectData>,
}

/// Where a restored item is.
#[derive(Clone, Copy, Debug)]
pub enum Holding {
    /// In the owner's backpack (the party's for a member of the pool).
    Pack,
    /// Equipped in a slot of a weapon set.
    Slot { slot: i32, set: i32 },
}

/// An item as a save's load puts it back: under its saved id, with its saved values over its
/// template's, in its owner's slot or backpack, and no event raised (the engine's restore of a
/// saved object sends none). An equipped item's stats are not added to its wearer's modifiers: the
/// save's properties already hold them; they are only kept to be taken off again.
pub fn restore_item(f: &mut Functions<'_>, owner: u32, saved: &SavedItem, holding: Holding) -> Option<u32> {
    let mut resref = saved.resref.to_ascii_lowercase();
    // The game makes some items from a base template and a material, naming them for both
    // (gen_im_arm_cht_mas_wms: the massive chest piece in the material wms): no .uti of that name, the
    // base's is the template, the saved material the rest.
    let template = loop {
        if let Some(t) = f.data.and_then(|d| d.item_template(&resref)) {
            break Some(t);
        }
        match resref.rfind('_') {
            Some(at) if at > 0 => resref.truncate(at),
            _ => break None,
        }
    };
    // An item whose template cannot be read (an add-in's, enciphered) is kept all the same, as the save has it: the
    // object, its slot or place in the backpack, its stack and flags; only what the template adds is missing.
    let t = template.unwrap_or_else(|| {
        f.log.push(format!("restore: no template for item {}", saved.resref));
        resref = saved.resref.to_ascii_lowercase();
        ItemTemplate {
            stack: saved.stack,
            value: saved.value,
            ..ItemTemplate::default()
        }
    });
    let tag = if !saved.tag.is_empty() {
        saved.tag.clone()
    } else if t.tag.is_empty() {
        resref.clone()
    } else {
        t.tag.clone()
    };
    let id = f.world.add_as(
        (saved.id != 0).then_some(saved.id),
        ObjectType::Item,
        &tag,
        &saved.resref.to_ascii_lowercase(),
        OBJECT_INVALID,
        [0.0; 3],
    );
    let mut data = ItemData::of(&t);
    data.stack = saved.stack.max(1);
    data.droppable = saved.droppable;
    data.damaged = saved.damaged;
    data.irremovable = saved.irremovable;
    data.indestructible = saved.indestructible;
    data.stealable = saved.stealable;
    data.plot = saved.plot;
    if saved.material != 0 {
        data.material = saved.material;
    }
    if saved.ability > 0 {
        data.ability = saved.ability;
    }
    data.value = saved.value;
    data.props = saved.props.clone();
    let mut locals = t.locals;
    for (k, v) in &saved.locals.ints {
        locals.ints.insert(k.clone(), *v);
    }
    for (k, v) in &saved.locals.floats {
        locals.floats.insert(k.clone(), *v);
    }
    for (k, v) in &saved.locals.strings {
        locals.strings.insert(k.clone(), v.clone());
    }
    for (k, v) in &saved.locals.resources {
        locals.resources.insert(k.clone(), v.clone());
    }
    for (k, v) in &saved.locals.objects {
        locals.objects.insert(k.clone(), *v);
    }
    let (base, material) = (data.base_item, data.material);
    // The runes are the slots' now (runes.rs), written back from them.
    let runes = std::mem::take(&mut data.props.subitems);
    let o = f.world.get_mut(id)?;
    o.item = Some(data);
    o.script = t.script;
    o.locals = locals;
    o.effects = saved.effects.clone();
    // The save's MaterialType goes through SetItemMaterialType (0x00758340), which sizes the slots, then its runes.
    f.fit_runes(id);
    f.restore_runes(id, &runes);
    match holding {
        Holding::Pack => f.put_in(owner, id),
        Holding::Slot { slot, set } => {
            let active = active_set(f.world, owner);
            let Some(c) = f.world.get_mut(owner) else {
                return Some(id);
            };
            if set == active || !WEAPON_SLOTS.contains(&slot) {
                c.equipped.insert(slot, id);
            } else {
                c.weapon_sets.insert((set, slot), id);
            }
            let (area, position) = (c.area, c.position);
            let applied = (set == active || !WEAPON_SLOTS.contains(&slot))
                .then(|| f.data.map(|d| stats_of(d, base, material)))
                .flatten()
                .unwrap_or_default();
            if let Some(o) = f.world.get_mut(id) {
                o.area = area;
                o.position = position;
                if let Some(i) = &mut o.item {
                    i.owner = owner;
                    i.applied = applied;
                }
            }
            // The style is not saved (the creature's writer 0x006B2470 writes none of the combat data, its restore
            // 0x006BE980 calls neither 0x006B8D40 nor 0x006BDC70; DAOLib dev/ITEMS.md, "When it is recomputed",
            // a9c9692): the Equipment loader (0x00797F70, vtable slot 27) sets the active set, then adds the items
            // (0x007626C0), and each active-set item's add callback runs the on-equip, whose recompute (0x006C1808)
            // is the style's. So it is worked out here as the on-equip of each item of the active set, after it
            // is placed, not for a stowed set's. The loader adds each item through the location's slot +4
            // (ItemLocation's add 0x00762240), whose every success joins at 0x00762558: item +0x4E8 set, then slot +0x54.
            // The same on-equip works the weapon condition out again and moves the conditional passives with it
            // (`0x0071B970` at `0x006C18A8`, outside the creature +0xC58 test that keeps a restored creature's items'
            // stats off: properties.rs, `restore_passives`; #303).
            // The on-equip's replay of the item's record (holder slot 5, 0x006C1859) outside the weapons' slots runs on a
            // load's equip too: 0x006C16E0's +0xC58 test keeps only the stats (0x0071B3C0, 0x00759A40) off a restored
            // creature, the replay is after it, before 0x0071B970 (#318).
            if !WEAPON_SLOTS.contains(&slot) {
                f.replay_item_effects(id);
            }
            if set == active || !WEAPON_SLOTS.contains(&slot) {
                f.recompute_weapon_style(owner);
                f.weapons_changed(owner);
            }
        }
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;
    use crate::item_props::{EVENT_ITEM_ONHIT, landed_blow};
    use crate::machine::{Op, Script};

    #[test]
    fn inventory_size_kept_and_items_none() {
        let mut world = World::default();
        // SetMaxInventorySize(80, OBJECT_INVALID); then GetMaxInventorySize(OBJECT_INVALID),
        // CountItemsByTag(OBJECT_SELF, "x") and GetItemPossessedBy(OBJECT_SELF, "x") left on the
        // stack.
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Object(OBJECT_INVALID)),
                Op::Const(Value::Int(80)),
                Op::Action { command: 405, args: 2 },
                Op::Const(Value::Object(OBJECT_INVALID)),
                Op::Action { command: 404, args: 1 },
                Op::Const(Value::String(Arc::from("x"))),
                Op::Const(Value::Object(0)),
                Op::Action { command: 380, args: 2 },
                Op::Const(Value::String(Arc::from("x"))),
                Op::Const(Value::Object(0)),
                Op::Action { command: 675, args: 2 },
                Op::Retn,
            ],
        ));
        let hero = world.hero();
        let mut machine = Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        assert_eq!(
            machine.stack(),
            [Value::Int(80), Value::Int(0), Value::Object(OBJECT_INVALID)]
        );
        assert_eq!(world.max_slots(hero), 80);
    }

    #[test]
    fn stores_keep_their_values() {
        use crate::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut w = World::default();
        let store = w.add(ObjectType::Store, "store", "store", w.module(), [0.0; 3]);
        // Infinite money and no price limit until set.
        assert_eq!(call(&mut w, store, 448, &[O(store)]), [I(-1)]);
        assert_eq!(call(&mut w, store, 450, &[O(store)]), [I(-1)]);
        // GetStoreMarkUp and GetStoreMarkDown answer the MaxBuyPrice (0x0065AB50).
        assert_eq!(call(&mut w, store, 452, &[O(store)]), [I(-1)]);
        call(&mut w, store, 451, &[O(store), I(90)]);
        call(&mut w, store, 453, &[O(store), I(150)]);
        call(&mut w, store, 314, &[O(store), I(25)]);
        assert_eq!(call(&mut w, store, 450, &[O(store)]), [I(90)]);
        assert_eq!(call(&mut w, store, 452, &[O(store)]), [I(90)]);
        assert_eq!(call(&mut w, store, 313, &[O(store)]), [I(90)]);
        let d = w.get(store).unwrap().store.as_ref().unwrap();
        assert_eq!((d.markup, d.markdown), (150, 25));
        // SetStoreMoney is the getter: the money pushed, nMoney left on the stack, nothing set.
        assert_eq!(call(&mut w, store, 449, &[O(store), I(500)]), [I(500), I(-1)]);
        assert_eq!(call(&mut w, store, 448, &[O(store)]), [I(-1)]);
        // Anything not a store: the defaults, and nothing kept.
        let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), [0.0; 3]);
        call(&mut w, store, 451, &[O(chest), I(7)]);
        assert!(w.get(chest).unwrap().state.is_empty() && w.get(chest).unwrap().store.is_none());
        assert_eq!(call(&mut w, store, 450, &[O(chest)]), [I(-1)]);
        assert_eq!(call(&mut w, store, 452, &[O(chest)]), [I(100)]);
        assert_eq!(call(&mut w, store, 313, &[O(OBJECT_INVALID)]), [I(100)]);
        // No item: no sub-items, no stack, cannot be used.
        assert_eq!(
            call(&mut w, store, 821, &[O(OBJECT_INVALID)]),
            [Value::Array(0x43, vec![])]
        );
        assert_eq!(call(&mut w, store, 299, &[O(OBJECT_INVALID)]), [I(0)]);
        assert_eq!(call(&mut w, store, 812, &[O(store), O(OBJECT_INVALID)]), [I(0)]);
    }

    /// The tables and templates a few items need: bitm_base, itemstatdefines, itemstats,
    /// materialtypes and materialrules as the game's rows have them (cut down), robes, light
    /// boots of material type 60 (leather, Material 2 here), a longsword, a greatsword, a kite
    /// shield and arrows; the template "mage" equips the robe (4) and boots (6) and carries a
    /// sword in its backpack.
    #[derive(Default)]
    struct Tables {
        ints: HashMap<(i32, String, i32), i32>,
        floats: HashMap<(i32, String, i32), f32>,
        strings: HashMap<(i32, String, i32), String>,
        items: HashMap<String, ItemTemplate>,
        creatures: HashMap<String, TemplateItems>,
        placeables: HashMap<String, Vec<TemplateItem>>,
    }

    impl Tables {
        fn new() -> Self {
            let mut t = Tables::default();
            let mut int = |table, column: &str, row, v| _ = t.ints.insert((table, column.to_ascii_lowercase(), row), v);
            // bitm_base: EquippableSlots, Type, StackSize, Ammo.
            for (base, slots, kind, stack, ammo) in [
                (38, 16, 4, 1, 0),  // clothing
                (1, 64, 4, 1, 0),   // light boots
                (2, 3, 2, 1, 0),    // longsword
                (5, 1, 2, 1, 0),    // greatsword
                (6, 2, 3, 1, 0),    // kite shield
                (19, 1, 6, 1, 27),  // shortbow
                (27, 4, 7, 99, 0),  // arrows
                (20, 1, 6, 1, 28),  // crossbow
                (28, 4, 7, 99, 0),  // bolts
                (21, 1, 5, 1, 101), // staff
                (101, 4, 7, 1, 0),  // the staff's bolt
            ] {
                int(BITM_BASE, "EquippableSlots", base, slots);
                int(BITM_BASE, "Type", base, kind);
                int(BITM_BASE, "StackSize", base, stack);
                int(BITM_BASE, "Ammo", base, ammo);
            }
            // bitm_base: WeaponWield (a longsword 2, a greatsword 3), BaseDamage.
            // A bow's projectile is its ammunition's (the core table's bows have none of their own).
            int(BITM_BASE, "Projectile", 27, 1);
            int(BITM_BASE, "Projectile", 28, 2);
            int(BITM_BASE, "Projectile", 101, 6);
            // A bow's own Projectile is never read (the engine's is the ammunition's).
            int(BITM_BASE, "Projectile", 19, 9);
            int(BITM_BASE, "WeaponWield", 2, 2);
            int(BITM_BASE, "WeaponWield", 5, 3);
            int(BITM_BASE, "BaseDamage", 2, 7);
            int(MATERIAL_TYPES, "Material", 60, 2);
            // apr_base's CombatModelTree: appearance 0 a humanoid's (as 1 to 3 have it), 4 a
            // dragon's.
            t.strings.insert(
                (TABLE_APPEARANCE, "combatmodeltree".into(), 0),
                "combat_humanoid.anb".into(),
            );
            t.strings.insert(
                (TABLE_APPEARANCE, "combatmodeltree".into(), 4),
                "c_dragona_cbt.anb".into(),
            );
            int(MATERIAL_TYPES, "Material", 82, 0);
            // TS_Material: progression 45 (all leather, cut down) is material type 82 at column 1,
            // 60 at columns 2, 3 and 8.
            int(TS_MATERIAL, "Material1", 45, 82);
            int(TS_MATERIAL, "Material2", 45, 60);
            int(TS_MATERIAL, "Material3", 45, 60);
            // bitm_base's ShowMaterial: boots show theirs; areadata 54's TargetLevel 7.
            int(BITM_BASE, "ShowMaterial", 1, 1);
            int(TABLE_AREA_DATA, "TargetLevel", 54, 7);
            int(TS_MATERIAL, "Material8", 45, 60);
            for (id, label, property) in [(1, "Armor", 11), (2, "Damage", 0), (3, "Defense", 10)] {
                int(ITEM_STAT_DEFINES, "CreatureProp", id, property);
                t.strings.insert((ITEM_STAT_DEFINES, "label".into(), id), label.into());
            }
            let mut float =
                |table, column: &str, row, v| _ = t.floats.insert((table, column.to_ascii_lowercase(), row), v);
            float(BITM_BASE, "CombatRating", 2, 2.0);
            float(ITEM_STATS, "Armor", 1, 0.75);
            float(ITEM_STATS, "Damage", 2, 7.0);
            float(ITEM_STATS, "Defense", 6, 5.0);
            float(MATERIAL_RULES, "Armor", 2, 1.2);
            float(MATERIAL_RULES, "Damage", 2, 1.1);
            float(MATERIAL_RULES, "Defense", 2, 0.0);
            float(BITM_BASE, "CombatRating", 2, 2.0);
            // A shortbow's Range, and a melee weapon's (a greatsword, which does not make it ranged).
            float(BITM_BASE, "Range", 19, 45.0);
            float(BITM_BASE, "Range", 5, 90.0);
            // itemprps: 1002 Increase Willpower (passive, modify property 3, 1 per power), 4001 +Fire damage (on hit).
            for (row, ip, effect, int0, float0) in [(1002, 1, 1012, 3, 1.0), (4001, 2, 1013, 2, 1.0)] {
                int(107, "IPType", row, ip);
                int(107, "Effect", row, effect);
                int(107, "Int0", row, int0);
                float(107, "Float0", row, float0);
            }
            for row in [1002, 4001] {
                t.strings.insert((107, "scalingvector".into(), row), "Float0".into());
            }
            let item = |base, material, tag: &str| ItemTemplate {
                base_item: base,
                material,
                stack: 1,
                tag: tag.into(),
                ability: -1,
                ..Default::default()
            };
            for (resref, base, material) in [
                ("robe", 38, 82),
                ("boots", 1, 60),
                ("sword", 2, 60),
                ("greatsword", 5, 60),
                ("shield", 6, 60),
                ("arrows", 27, 0),
            ] {
                t.items.insert(resref.into(), item(base, material, resref));
            }
            // A robe with +2 Willpower and a fire brand; a duplicate property and one with no power are dropped.
            t.items.insert(
                "wise_robe".into(),
                ItemTemplate {
                    properties: vec![(1002, 2), (4001, 1), (1002, 5), (1003, 0)],
                    ..item(38, 82, "wise_robe")
                },
            );
            // Boots that scale (MaterialProgress 45), and a shortbow.
            let mut scaling = item(1, 60, "scaling_boots");
            scaling.material_progress = 45;
            t.items.insert("scaling_boots".into(), scaling);
            t.items.insert("bow".into(), item(19, 0, "bow"));
            let entry = |resref: &str, slot| TemplateItem {
                resref: resref.into(),
                stack: 1,
                slot,
                set: -1,
                droppable: false,
                stealable: false,
            };
            t.creatures.insert(
                "mage".into(),
                TemplateItems {
                    equipped: vec![entry("robe", 4), entry("boots", 6)],
                    backpack: vec![entry("sword", 255)],
                },
            );
            t.placeables.insert(
                "chest".into(),
                vec![
                    TemplateItem {
                        stack: 3,
                        droppable: true,
                        ..entry("sword", 255)
                    },
                    entry("robe", 255),
                    entry("nothing", 255),
                ],
            );
            t
        }
    }

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
            self.ints.get(&(table, column.to_ascii_lowercase(), row)).copied()
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<f32> {
            self.floats.get(&(table, column.to_ascii_lowercase(), row)).copied()
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<String> {
            self.strings.get(&(table, column.to_ascii_lowercase(), row)).cloned()
        }
        fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
            self.items.get(resref).cloned()
        }
        fn creature_items(&self, resref: &str) -> Option<TemplateItems> {
            self.creatures.get(resref).cloned()
        }
        fn object_template(&self, resref: &str) -> Option<crate::game::ObjectTemplate> {
            (resref == "mage.utc").then(|| crate::game::ObjectTemplate {
                tag: "a_mage".into(),
                script: String::new(),
                locals: Default::default(),
                state: Vec::new(),
                abilities: Vec::new(),
                perception_range: None,
                appearance: 12,
                dialog: String::new(),
                sound_set: String::new(),
            })
        }
        fn placeable_items(&self, resref: &str) -> Vec<TemplateItem> {
            self.placeables.get(resref).cloned().unwrap_or_default()
        }
    }

    /// Calls a script function with arguments, with the tables, and answers what it left.
    fn call(world: &mut World, data: &Tables, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut f = Functions::new(world);
        f.data = Some(data);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    use Value::{Float as F, Int as I, Object as O};

    fn s(text: &str) -> Value {
        Value::String(Arc::from(text))
    }

    fn armour(w: &World, c: u32) -> f32 {
        crate::combat::property(w.get(c).unwrap(), 11, crate::properties::TOTAL)
    }

    fn creature(w: &mut World) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        w.add(ObjectType::Creature, "c", "c", area, [0.0; 3])
    }

    #[test]
    fn created_equipped_and_unequipped() {
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        // CreateItemOnObject("boots.uti", c): into the backpack, INVENTORY_ADDED queued.
        let boots = call(&mut w, &data, c, 212, &[s("boots.uti"), O(c), I(1), s(""), I(0), I(1)]);
        let [O(boots)] = boots[..] else { panic!("{boots:?}") };
        assert_eq!(w.get(c).unwrap().inventory, [boots]);
        assert_eq!(w.get(boots).unwrap().kind, ObjectType::Item);
        assert_eq!(w.get(boots).unwrap().tag, "boots");
        assert_eq!(w.waiting(), 1);
        // Not a chest: refused. In its slot (255 lets it choose): 0.75 × leather's 1.2 armour.
        assert_eq!(call(&mut w, &data, c, 392, &[O(c), O(boots), I(4), I(-1)]), [I(0)]);
        assert_eq!(call(&mut w, &data, c, 392, &[O(c), O(boots), I(255), I(-1)]), [I(1)]);
        assert_eq!(w.get(c).unwrap().equipped.get(&6), Some(&boots));
        assert!(w.get(c).unwrap().inventory.is_empty());
        assert!((armour(&w, c) - 0.9).abs() < 1e-6);
        assert_eq!(call(&mut w, &data, c, 401, &[I(6), O(c), I(-1)]), [O(boots)]);
        assert_eq!(call(&mut w, &data, c, 358, &[O(boots)]), [I(6)]);
        assert_eq!(call(&mut w, &data, c, 305, &[O(boots), I(1)]), [F(0.75 * 1.2)]);
        // Unequipped: back to the backpack, its armour off.
        assert_eq!(call(&mut w, &data, c, 393, &[O(c), O(boots)]), [I(1)]);
        assert!(w.get(c).unwrap().equipped.is_empty());
        assert_eq!(w.get(c).unwrap().inventory, [boots]);
        assert_eq!(armour(&w, c), 0.0);
        assert_eq!(call(&mut w, &data, c, 358, &[O(boots)]), [I(255)]);
        // Equipped again and destroyed: out of its slot, its armour off.
        call(&mut w, &data, c, 392, &[O(c), O(boots), I(6), I(-1)]);
        call(&mut w, &data, c, 214, &[O(boots), I(0)]);
        assert!(w.get(c).unwrap().equipped.is_empty());
        assert_eq!(armour(&w, c), 0.0);
    }

    /// CreateItemOnObject into the party's inventory raises the "Items received" alert (`CCParty` OnItemAdded 0x006313A0, 0x00629620)
    /// unless bSuppressNotification sets the flag 0x4, or the game is loading; into a creature outside the pool, none.
    #[test]
    fn items_made_for_the_party_raise_the_items_received_alert_unless_suppressed_or_loading() {
        let data = Tables::new();
        let mut w = World::default();
        let stranger = creature(&mut w);
        let hero = w.hero();
        let make = |w: &mut World, to: u32, suppress: i32| {
            call(
                w,
                &data,
                to,
                212,
                &[s("boots.uti"), O(to), I(1), s(""), I(suppress), I(1)],
            );
            crate::party::take_items_alert(w)
        };
        assert!(make(&mut w, hero, 0));
        assert!(!crate::party::take_items_alert(&mut w), "taken once");
        assert!(!make(&mut w, hero, 1));
        assert!(!make(&mut w, stranger, 0));
        w.interface.game_mode = 9;
        assert!(!make(&mut w, hero, 0));
        assert_eq!(w.inventory_flags, 0, "the flags put back after the adds");
    }

    /// AddItemVisualEffect (0x0065D4A0) asks the wearer +0x4A8, which only the active set's on-equip sets: an item in
    /// the other weapon set has its effect stored in its record, not started; one in the active set has it started.
    #[test]
    fn an_item_visual_effect_waits_on_an_item_of_the_other_weapon_set() {
        let data = Tables::new();
        let (mut w, c) = rigged(&data);
        let stored = made(&mut w, 2);
        let worn = made(&mut w, 3);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, stored, SLOT_MAIN, 1));
        assert!(f.equip(c, worn, SLOT_MAIN, -1));
        f.world.applied_visuals.clear();
        f.add_item_visual_effect(stored, 77);
        f.add_item_visual_effect(worn, 78);
        // Both in their item's record; only the worn one's started (its holder in object 0, for the host).
        let record = |w: &World, i: u32| w.get(i).unwrap().effects.clone();
        assert_eq!(record(f.world, stored).len(), 1);
        assert!(record(f.world, stored)[0].objects.is_empty());
        assert_eq!(record(f.world, worn)[0].objects, [worn]);
        let worn_id = record(f.world, worn)[0].id;
        assert_eq!(f.world.applied_visuals, [(worn, worn_id, 78)]);
    }

    /// #39: item +0x158 is the item's ordinary effect record (effect_access.md, read 2026-10-29): AddItemVisualEffect on an
    /// unequipped item stores the effect there, not started; the on-equip (0x006C16E0) replays the record through holder
    /// slot 5 for a slot other than 0 to 2, before EQUIP; the unequip keeps it, so the next equip plays it again; the
    /// removals and GetItemVisualEffectsIDs walk the one record.
    #[test]
    fn item_visual_effects_stored_replayed_on_equip_and_removed_by_id() {
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        let boots = call(&mut w, &data, c, 212, &[s("boots.uti"), O(c), I(1), s(""), I(0), I(1)]);
        let [O(boots)] = boots[..] else { panic!("{boots:?}") };
        // Not equipped: stored in the record, not started.
        call(&mut w, &data, c, 780, &[O(boots), I(77)]);
        let e = w.get(boots).unwrap().effects[0].clone();
        assert_eq!(
            (e.kind, e.duration_type, e.creator, e.ints.clone()),
            (4, 3, boots, vec![77])
        );
        assert!(e.objects.is_empty() && w.applied_visuals.is_empty());
        // GetItemVisualEffectsIDs: the record's type-4 ids (0x00673BE0); a creature's, none.
        assert_eq!(
            call(&mut w, &data, c, 781, &[O(boots)]),
            [Value::Array(0x40, vec![I(e.id)])]
        );
        assert_eq!(call(&mut w, &data, c, 781, &[O(c)]), [Value::Array(0x40, vec![])]);
        // Equipped in a slot other than the weapons': the record replayed, the item the effect's holder.
        call(&mut w, &data, c, 392, &[O(c), O(boots), I(255), I(-1)]);
        assert_eq!(w.get(boots).unwrap().effects.len(), 1);
        assert_eq!(w.get(boots).unwrap().effects[0].objects, [boots]);
        assert_eq!(w.applied_visuals, [(boots, e.id, 77)]);
        // Unequipped: kept; equipped again: played again.
        w.applied_visuals.clear();
        call(&mut w, &data, c, 393, &[O(c), O(boots)]);
        assert_eq!(w.get(boots).unwrap().effects.len(), 1);
        call(&mut w, &data, c, 392, &[O(c), O(boots), I(255), I(-1)]);
        assert_eq!(w.applied_visuals, [(boots, e.id, 77)]);
        // Equipped: a new one on it at once, permanent, the item its creator and holder; listed with the first.
        call(&mut w, &data, c, 780, &[O(boots), I(78)]);
        let e2 = w.get(boots).unwrap().effects[1].clone();
        assert_eq!(
            (e2.kind, e2.duration_type, e2.creator, e2.objects[0]),
            (4, 3, boots, boots)
        );
        assert_eq!(
            call(&mut w, &data, c, 781, &[O(boots)]),
            [Value::Array(0x40, vec![I(e.id), I(e2.id)])]
        );
        // Removed by its id, not by its row.
        call(&mut w, &data, c, 782, &[O(boots), I(78)]);
        assert_eq!(w.get(boots).unwrap().effects.len(), 2);
        call(&mut w, &data, c, 782, &[O(boots), I(e2.id)]);
        assert_eq!(w.get(boots).unwrap().effects.len(), 1);
        // RemoveAllItemVisualEffects: the stored one goes too (the one record).
        call(&mut w, &data, c, 783, &[O(boots)]);
        assert!(w.get(boots).unwrap().effects.is_empty());
        // Not an item: nothing.
        call(&mut w, &data, c, 780, &[O(c), I(77)]);
        assert!(w.get(c).unwrap().effects.is_empty());
    }

    #[test]
    fn stacks_hands_and_material() {
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        // 250 arrows: stacks of 99, 99 and 52; two swords: two items.
        let arrows = call(
            &mut w,
            &data,
            c,
            212,
            &[s("arrows"), O(c), I(250), s("quiver"), I(0), I(1)],
        );
        let [O(arrows)] = arrows[..] else { panic!() };
        assert_eq!(call(&mut w, &data, c, 300, &[O(arrows)]), [I(99)]);
        assert_eq!(call(&mut w, &data, c, 380, &[O(c), s("quiver")]), [I(250)]);
        call(&mut w, &data, c, 212, &[s("sword"), O(c), I(2), s(""), I(0), I(0)]);
        assert_eq!(call(&mut w, &data, c, 380, &[O(c), s("sword")]), [I(2)]);
        let sword = call(&mut w, &data, c, 675, &[O(c), s("sword")]);
        let [O(sword)] = sword[..] else { panic!() };
        assert_eq!(call(&mut w, &data, c, 295, &[O(sword)]), [I(0)]);
        // Sword and shield; a greatsword clears the shield into the backpack.
        let shield = call(&mut w, &data, c, 212, &[s("shield"), O(c), I(1), s(""), I(0), I(1)]);
        let [O(shield)] = shield[..] else { panic!() };
        call(&mut w, &data, c, 392, &[O(c), O(sword), I(0), I(-1)]);
        call(&mut w, &data, c, 392, &[O(c), O(shield), I(1), I(-1)]);
        assert_eq!(w.get(c).unwrap().equipped.len(), 2);
        let great = call(&mut w, &data, c, 212, &[s("greatsword"), O(c), I(1), s(""), I(0), I(1)]);
        let [O(great)] = great[..] else { panic!() };
        call(&mut w, &data, c, 392, &[O(c), O(great), I(0), I(-1)]);
        let o = w.get(c).unwrap();
        assert_eq!(o.equipped.values().copied().collect::<Vec<_>>(), [great]);
        assert!(o.inventory.contains(&sword) && o.inventory.contains(&shield));
        // The shield's defense: 5 × leather's (0, counted as 1); a second set holds the sword.
        call(&mut w, &data, c, 392, &[O(c), O(shield), I(1), I(-1)]);
        assert_eq!(w.get(c).unwrap().equipped.get(&0), None);
        let defense = |w: &World| crate::combat::property(w.get(c).unwrap(), 10, crate::properties::MODIFIER);
        assert_eq!(defense(&w), 5.0);
        call(&mut w, &data, c, 392, &[O(c), O(sword), I(0), I(1)]);
        assert_eq!(w.get(c).unwrap().weapon_sets.get(&(1, 0)), Some(&sword));
        assert_eq!(call(&mut w, &data, c, 401, &[I(0), O(c), I(1)]), [O(sword)]);
        assert_eq!(call(&mut w, &data, c, 401, &[I(0), O(c), I(-1)]), [O(OBJECT_INVALID)]);
        // Switched to set 1: the sword in hand, the shield waiting in set 0, its defense off.
        call(&mut w, &data, c, 273, &[O(c), I(1)]);
        assert_eq!(call(&mut w, &data, c, 401, &[I(0), O(c), I(-1)]), [O(sword)]);
        assert_eq!(w.get(c).unwrap().weapon_sets.get(&(0, 1)), Some(&shield));
        assert_eq!(defense(&w), 0.0);
        // The boots' material changed while worn: leather's armour off, iron-less's on.
        let boots = call(&mut w, &data, c, 212, &[s("boots"), O(c), I(1), s(""), I(0), I(1)]);
        let [O(boots)] = boots[..] else { panic!() };
        call(&mut w, &data, c, 392, &[O(c), O(boots), I(255), I(-1)]);
        assert!((armour(&w, c) - 0.9).abs() < 1e-6);
        call(&mut w, &data, c, 137, &[O(boots), I(82)]);
        assert!((armour(&w, c) - 0.75).abs() < 1e-6);
        // RemoveItemsByTag: 100 arrows, one stack and one from the next.
        call(&mut w, &data, c, 379, &[O(c), s("quiver"), I(100)]);
        assert_eq!(call(&mut w, &data, c, 380, &[O(c), s("quiver")]), [I(150)]);
        // Moved to a chest, all of the backpack.
        let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), [0.0; 3]);
        call(&mut w, &data, c, 350, &[O(c), O(chest)]);
        assert!(w.get(c).unwrap().inventory.is_empty());
        let in_chest = call(&mut w, &data, c, 180, &[O(chest), I(1), I(0), s(""), I(0)]);
        let [Value::Array(_, in_chest)] = &in_chest[..] else {
            panic!()
        };
        assert_eq!(in_chest.len(), 4); // two arrow stacks, the second sword and the greatsword
    }

    #[test]
    fn stack_sizes_ratings_and_abilities() {
        // items.md: a non-stacking item's stack and maximum are 1; SetItemStackSize clamps to 0..
        // StackSize, a non-stacking item unchanged, 0 or less destroying the stack.
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        let sword = call(&mut w, &data, c, 212, &[s("sword"), O(c), I(1), s(""), I(0), I(1)]);
        let [O(sword)] = sword[..] else { panic!() };
        let arrows = call(&mut w, &data, c, 212, &[s("arrows"), O(c), I(40), s(""), I(0), I(1)]);
        let [O(arrows)] = arrows[..] else { panic!() };
        assert_eq!(call(&mut w, &data, c, 299, &[O(sword)]), [I(1)]);
        assert_eq!(call(&mut w, &data, c, 299, &[O(arrows)]), [I(99)]);
        call(&mut w, &data, c, 301, &[O(sword), I(5)]);
        assert_eq!(call(&mut w, &data, c, 300, &[O(sword)]), [I(1)]);
        call(&mut w, &data, c, 301, &[O(arrows), I(500)]);
        assert_eq!(call(&mut w, &data, c, 300, &[O(arrows)]), [I(99)]);
        // A creature is no item: 0.
        assert_eq!(call(&mut w, &data, c, 300, &[O(c)]), [I(0)]);
        call(&mut w, &data, c, 301, &[O(arrows), I(-3)]);
        assert!(w.get(arrows).is_none());
        assert!(!w.get(c).unwrap().inventory.contains(&arrows));
        // GetItemAttackRating: bitm_base's CombatRating.
        assert_eq!(call(&mut w, &data, c, 134, &[O(sword)]), [F(2.0)]);
        assert_eq!(call(&mut w, &data, c, 134, &[O(c)]), [F(0.0)]);
        // SetItemAbilityId: the ability set, its three arguments taken (the exe leaves nPower).
        assert_eq!(call(&mut w, &data, c, 191, &[O(sword), I(300), I(1)]), []);
        assert_eq!(call(&mut w, &data, c, 190, &[O(sword)]), [I(300)]);
    }

    #[test]
    fn removed_counted_found_and_moved() {
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        let arrows = call(&mut w, &data, c, 212, &[s("arrows"), O(c), I(30), s("x"), I(0), I(1)]);
        let [O(arrows)] = arrows[..] else { panic!() };
        // RemoveItem with 0 takes the whole stack, with 10 of 30 splits.
        call(&mut w, &data, c, 403, &[O(arrows), I(10)]);
        assert_eq!(call(&mut w, &data, c, 300, &[O(arrows)]), [I(20)]);
        // The split's copy is taken and its holder told: INVENTORY_REMOVED of the copy, not of the stack.
        let removed: Vec<u32> = w
            .pending_events()
            .into_iter()
            .filter(|(to, q)| *to == c && q.event.kind == EVENT_INVENTORY_REMOVED)
            .map(|(_, q)| q.event.objects[0])
            .collect();
        assert!(matches!(removed[..], [copy] if copy != arrows && w.get(copy).is_none_or(|o| o.destroy_at.is_some())));
        call(&mut w, &data, c, 403, &[O(arrows), I(0)]);
        assert!(w.get(arrows).is_none());
        // Two swords tagged "x", one worn: counted 1 each; GetItemPossessedBy finds the
        // backpack's first.
        let worn = call(&mut w, &data, c, 212, &[s("sword"), O(c), I(1), s("x"), I(0), I(1)]);
        let [O(worn)] = worn[..] else { panic!() };
        call(&mut w, &data, c, 392, &[O(c), O(worn), I(0), I(-1)]);
        let carried = call(&mut w, &data, c, 212, &[s("sword"), O(c), I(1), s("x"), I(0), I(1)]);
        let [O(carried)] = carried[..] else { panic!() };
        assert_eq!(call(&mut w, &data, c, 380, &[O(c), s("x")]), [I(2)]);
        assert_eq!(call(&mut w, &data, c, 675, &[O(c), s("x")]), [O(carried)]);
        // RemoveItemsByTag with no count leaves the worn one; with a count it takes it.
        call(&mut w, &data, c, 379, &[O(c), s("x"), I(-1)]);
        assert!(w.get(carried).is_none());
        assert!(w.get(worn).is_some());
        call(&mut w, &data, c, 379, &[O(c), s("x"), I(1)]);
        assert!(w.get(worn).is_none());
        // MoveItem takes the item from wherever it is, the source only a possessor; not from
        // an item or to one.
        let other = w.add(ObjectType::Creature, "o", "o", w.module(), [0.0; 3]);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), [0.0; 3]);
        let sword = call(&mut w, &data, c, 212, &[s("sword"), O(c), I(1), s(""), I(0), I(1)]);
        let [O(sword)] = sword[..] else { panic!() };
        call(&mut w, &data, c, 349, &[O(sword), O(chest), O(sword)]);
        assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().owner, c);
        call(&mut w, &data, c, 349, &[O(other), O(chest), O(sword)]);
        assert!(w.get(chest).unwrap().inventory.contains(&sword));
        assert!(w.get(c).unwrap().inventory.is_empty());
        // SetMaxInventorySize: 1 to 125; a creature outside the pool sets its own backpack's, OBJECT_INVALID
        // the party's (the hero's); not for a placeable.
        let hero = w.hero();
        call(&mut w, &data, c, 405, &[I(500), O(c)]);
        assert_eq!((w.max_slots(c), w.max_slots(hero)), (125, 96));
        call(&mut w, &data, c, 405, &[I(-4), O(OBJECT_INVALID)]);
        assert_eq!((w.max_slots(c), w.max_slots(hero)), (125, 1));
        call(&mut w, &data, c, 405, &[I(60), O(chest)]);
        assert_eq!(w.max_slots(chest), 96);
    }

    /// A pool member's items listed (GetItemsInInventory, option 0 the backpack, 2 the equipment).
    fn listed(w: &mut World, data: &Tables, of: u32, option: i32) -> Vec<Value> {
        let v = call(w, data, of, ITEMS_IN_INVENTORY, &[O(of), I(option), I(0), s(""), I(0)]);
        let [Value::Array(_, items)] = &v[..] else {
            panic!("{v:?}")
        };
        items.clone()
    }

    #[test]
    fn a_follower_joining_the_pool_moves_its_pack_and_money_into_the_partys() {
        let data = Tables::new();
        let mut w = World::default();
        let (hero, f) = (w.hero(), creature(&mut w));
        let make = |w: &mut World, who: u32, what: &str| {
            let v = call(w, &data, hero, 212, &[s(what), O(who), I(1), s(""), I(0), I(1)]);
            let [O(i)] = v[..] else { panic!() };
            i
        };
        let (mine, spare) = (make(&mut w, hero, "robe"), make(&mut w, f, "shield"));
        let plot = make(&mut w, f, "sword");
        w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
        call(&mut w, &data, hero, 409, &[I(7500), O(hero), I(0)]);
        call(&mut w, &data, hero, 409, &[I(40), O(f), I(0)]);
        // Outside the pool, its own pack and purse: the hero does not see them.
        assert_eq!(
            (w.get(f).unwrap().inventory.clone(), w.backpack(hero)),
            (vec![spare, plot], &[mine][..])
        );
        assert_eq!(call(&mut w, &data, hero, 408, &[O(hero)]), [I(7500)]);
        call(&mut w, &data, hero, 706, &[O(f), I(2)]);
        // Joined: its pack in the party's, its money in the purse, its own Inventory empty.
        let party = w.party();
        assert!(w.get(f).unwrap().inventory.is_empty() && w.get(hero).unwrap().inventory.is_empty());
        assert_eq!(w.get(party).unwrap().inventory, [mine, spare, plot]);
        assert_eq!(w.get(spare).unwrap().item.as_ref().unwrap().owner, party);
        assert_eq!(w.get(party).unwrap().state["money"], 7540);
        assert!(!w.get(f).unwrap().state.contains_key("money"));
        assert_eq!(call(&mut w, &data, hero, 408, &[O(f)]), [I(7540)]);
        // Leaving the pool leaves everything with the party (0x006A29A0: a new empty Inventory).
        call(&mut w, &data, hero, 706, &[O(f), I(0)]);
        assert_eq!(w.backpack(hero), [mine, spare, plot]);
        assert!(w.backpack(f).is_empty());
        assert_eq!(call(&mut w, &data, hero, 408, &[O(f)]), [I(0)]);
    }

    #[test]
    fn the_pool_join_merges_stacks_keeps_the_limit_and_events_go_to_the_party_and_the_controlled() {
        // The join's move (0x006A8C10, lib-agent-2-pinv-events.md): stacks merged, the slot limit kept,
        // what fits nowhere left in the creature's own list. The shared pack's events go to the party
        // object, then to the controlled creature (0x006313A0).
        let data = Tables::new();
        let mut w = World::default();
        let (hero, f, party) = (w.hero(), creature(&mut w), w.party());
        let make = |w: &mut World, who: u32, what: &str, n: i32| {
            let v = call(w, &data, hero, 212, &[s(what), O(who), I(n), s(""), I(0), I(1)]);
            let [O(i)] = v[..] else { panic!() };
            i
        };
        let quiver = make(&mut w, hero, "arrows", 5);
        let (theirs, a, b) = (
            make(&mut w, f, "arrows", 3),
            make(&mut w, f, "sword", 1),
            make(&mut w, f, "shield", 1),
        );
        // Room for one more entry: the arrows merge, the sword fits, the shield does not.
        w.get_mut(party).unwrap().state.insert(crate::world::MAX_SLOTS, 2);
        call(&mut w, &data, hero, 706, &[O(f), I(2)]);
        assert_eq!(w.get(party).unwrap().inventory, [quiver, a]);
        assert_eq!(w.get(quiver).unwrap().item.as_ref().unwrap().stack, 8);
        assert!(w.get(theirs).is_none_or(|o| o.destroy_at.is_some()));
        assert_eq!(w.get(f).unwrap().inventory, [b]);
        // The shared pack's events: the party object, then the controlled creature (the hero).
        assert_eq!(w.inventory_recipients(f), [party, hero]);
        assert_eq!(w.inventory_recipients(hero), [party, hero]);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), [0.0; 3]);
        assert_eq!(w.inventory_recipients(chest), [chest]);
    }

    #[test]
    fn two_members_see_one_backpack_and_keep_their_own_equipment() {
        let data = Tables::new();
        let mut w = World::default();
        let (hero, f) = (w.hero(), creature(&mut w));
        call(&mut w, &data, hero, 706, &[O(f), I(1)]);
        let give = |w: &mut World, who: u32, what: &str| {
            let v = call(w, &data, hero, 212, &[s(what), O(who), I(1), s(""), I(0), I(1)]);
            let [O(i)] = v[..] else { panic!() };
            i
        };
        // Given to either member: the one backpack.
        let (robe, boots) = (give(&mut w, hero, "robe"), give(&mut w, f, "boots"));
        assert_eq!(listed(&mut w, &data, hero, 0), [O(robe), O(boots)]);
        assert_eq!(listed(&mut w, &data, f, 0), [O(robe), O(boots)]);
        assert_eq!(call(&mut w, &data, hero, 380, &[O(f), s("robe")]), [I(1)]);
        assert_eq!(call(&mut w, &data, hero, 675, &[O(f), s("robe")]), [O(robe)]);
        assert_eq!(call(&mut w, &data, hero, 675, &[O(hero), s("boots")]), [O(boots)]);
        let party = w.party();
        assert_eq!(call(&mut w, &data, hero, 675, &[O(party), s("boots")]), [O(boots)]);
        // The follower wears the boots: off the shared backpack, in its own equipment only.
        assert_eq!(call(&mut w, &data, hero, 392, &[O(f), O(boots), I(6), I(-1)]), [I(1)]);
        assert_eq!(listed(&mut w, &data, hero, 0), [O(robe)]);
        assert_eq!(listed(&mut w, &data, f, 0), [O(robe)]);
        assert_eq!(listed(&mut w, &data, f, 2), [O(boots)]);
        assert!(listed(&mut w, &data, hero, 2).is_empty());
        // CountItemsByTag adds the creature's own equipment to the party's backpack.
        assert_eq!(call(&mut w, &data, hero, 380, &[O(f), s("boots")]), [I(1)]);
        assert_eq!(call(&mut w, &data, hero, 380, &[O(hero), s("boots")]), [I(0)]);
        // Unequipped, it goes back to the shared one; the size is shared too.
        call(&mut w, &data, hero, 393, &[O(f), O(boots)]);
        assert_eq!(listed(&mut w, &data, hero, 0), [O(robe), O(boots)]);
        call(&mut w, &data, hero, 405, &[I(40), O(f)]);
        assert_eq!(call(&mut w, &data, hero, 404, &[O(hero)]), [I(40)]);
        assert_eq!(call(&mut w, &data, hero, 404, &[O(OBJECT_INVALID)]), [I(40)]);
        // MoveItem to the other member: already in the one inventory, nothing moves.
        call(&mut w, &data, hero, 349, &[O(hero), O(f), O(robe)]);
        assert_eq!(listed(&mut w, &data, f, 0), [O(robe), O(boots)]);
    }

    #[test]
    fn stored_in_a_chest_and_restored() {
        // inventory.md: the party's backpack, not its plot items or what is worn, into a chest;
        // a follower's equipment, every set's, with its slots; each restored where it was.
        let data = Tables::new();
        let mut w = World::default();
        let hero = w.hero();
        let follower = creature(&mut w);
        call(&mut w, &data, hero, 706, &[O(follower), I(1)]);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), [0.0; 3]);
        let make = |w: &mut World, who: u32, what: &str| {
            let v = call(w, &data, hero, 212, &[s(what), O(who), I(1), s(""), I(0), I(1)]);
            let [O(i)] = v[..] else { panic!() };
            i
        };
        let carried = make(&mut w, follower, "sword");
        let plot = make(&mut w, hero, "robe");
        w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
        let worn = make(&mut w, follower, "greatsword");
        call(&mut w, &data, hero, 392, &[O(follower), O(worn), I(0), I(-1)]);
        let spare = make(&mut w, follower, "shield");
        call(&mut w, &data, hero, 392, &[O(follower), O(spare), I(1), I(1)]);
        call(&mut w, &data, hero, 345, &[O(chest)]);
        // One party backpack: the hero's, the follower's and the party's are the same list.
        let held = |w: &World, o: u32| w.backpack(o).to_vec();
        assert_eq!(held(&w, chest), [carried]);
        assert_eq!(held(&w, hero), [plot]);
        assert_eq!(held(&w, follower), [plot]);
        assert_eq!(held(&w, w.party()), [plot]);
        assert_eq!(w.get(chest).unwrap().state["interactive"], 1);
        call(&mut w, &data, hero, 346, &[O(follower), O(chest)]);
        assert_eq!(held(&w, chest).len(), 3);
        assert!(w.get(follower).unwrap().equipped.is_empty() && w.get(follower).unwrap().weapon_sets.is_empty());
        // The party's back into the hero's backpack (the party's); the follower's back to its
        // slots, each set's.
        call(&mut w, &data, hero, 347, &[O(chest)]);
        assert!(held(&w, hero).contains(&carried));
        call(&mut w, &data, hero, 348, &[O(follower), O(chest)]);
        assert_eq!(w.get(follower).unwrap().equipped.get(&0), Some(&worn));
        assert_eq!(w.get(follower).unwrap().weapon_sets.get(&(1, 1)), Some(&spare));
        assert!(held(&w, chest).is_empty());
    }

    #[test]
    fn loaded_from_a_template() {
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        let old = call(&mut w, &data, c, 212, &[s("sword"), O(c), I(1), s(""), I(0), I(1)]);
        let [O(old)] = old[..] else { panic!() };
        call(&mut w, &data, c, 392, &[O(c), O(old), I(0), I(-1)]);
        // Without bReplaceInventory: the equipped sword destroyed, robe and boots worn, the
        // backpack left.
        call(&mut w, &data, c, 340, &[O(c), s("mage"), I(0)]);
        let o = w.get(c).unwrap();
        assert!(w.get(old).is_none());
        assert_eq!(o.equipped.keys().copied().collect::<Vec<_>>(), [4, 6]);
        assert!(o.inventory.is_empty());
        let robe = o.equipped[&4];
        assert_eq!(w.get(robe).unwrap().resref, "robe");
        assert_eq!(call(&mut w, &data, c, 295, &[O(robe)]), [I(0)]);
        assert!((armour(&w, c) - 0.9).abs() < 1e-6);
        // Again, replacing: the old ones gone, the armour not counted twice, the sword carried.
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        give_template_items(&mut f, c, "mage.utc");
        let o = w.get(c).unwrap();
        assert!(w.get(robe).is_none());
        assert_eq!(o.equipped.len(), 2);
        assert_eq!(o.inventory.len(), 1);
        assert!((armour(&w, c) - 0.9).abs() < 1e-6);
        // The creature destroyed takes its items with it.
        let held: Vec<u32> = o.equipped.values().chain(&o.inventory).copied().collect();
        w.destroy(c);
        assert!(held.iter().all(|i| w.get(*i).is_none()));
    }

    /// A creature made from its template (CreateObject, the remote's spawn) has its appearance, and the
    /// same items a placed one is given: equipped in their slots, the backpack's carried, with the
    /// entry's stack and flags.
    #[test]
    fn a_created_creature_has_its_templates_appearance_and_items() {
        let mut data = Tables::new();
        data.creatures.get_mut("mage").unwrap().backpack[0].stack = 4;
        data.creatures.get_mut("mage").unwrap().backpack[0].droppable = true;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "area", "area", w.module(), [0.0; 3]);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        let l = crate::Location {
            area,
            position: [0.0; 3],
            facing: 0.0,
            orientation: None,
        };
        let c = f.create_object(32, "mage.utc", l, "", true);
        let o = w.get(c).unwrap();
        assert_eq!(o.appearance, 12);
        assert_eq!(o.equipped.keys().copied().collect::<Vec<_>>(), [4, 6]);
        assert_eq!(w.get(o.equipped[&4]).unwrap().resref, "robe");
        assert_eq!(o.inventory.len(), 1);
        let i = w.get(o.inventory[0]).unwrap().item.as_ref().unwrap();
        assert_eq!((i.stack, i.droppable), (4, true));
    }

    #[test]
    fn a_placeable_takes_its_templates_items() {
        let data = Tables::new();
        let mut w = World::default();
        let chest = w.add(ObjectType::Placeable, "chest", "chest", OBJECT_INVALID, [0.0; 3]);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        give_placeable_items(&mut f, chest, "chest.utp");
        let o = w.get(chest).unwrap();
        // The entry whose item is not there is skipped; the others are kept in the list's order.
        assert_eq!(o.inventory.len(), 2);
        let first = w.get(o.inventory[0]).unwrap();
        assert_eq!(first.resref, "sword");
        let i = first.item.as_ref().unwrap();
        assert_eq!((i.stack, i.droppable, i.owner), (3, true, chest));
        assert_eq!(w.get(o.inventory[1]).unwrap().resref, "robe");
        // A creature is not given a placeable's items.
        let c = creature(&mut w);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        give_placeable_items(&mut f, c, "chest");
        assert!(w.get(c).unwrap().inventory.is_empty());
    }

    #[test]
    fn the_weapon_style_and_the_weapons_columns() {
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        let make = |w: &mut World, resref| {
            let made = call(w, &data, c, 212, &[s(resref), O(c), I(1), s(""), I(0), I(1)]);
            let [O(item)] = made[..] else { panic!("{made:?}") };
            item
        };
        let equip = |w: &mut World, item, slot| call(w, &data, c, 392, &[O(c), O(item), I(slot), I(-1)]);
        let style = |w: &mut World| call(w, &data, c, 354, &[O(c)]);
        // GetWeaponStyle: none unarmed; a longsword alone or with a shield single; two dual; a
        // greatsword two-handed; a bow none; an off-hand sword alone none.
        assert_eq!(style(&mut w), [I(0)]);
        let sword = make(&mut w, "sword");
        equip(&mut w, sword, 0);
        assert_eq!(style(&mut w), [I(1)]);
        let shield = make(&mut w, "shield");
        equip(&mut w, shield, 1);
        assert_eq!(style(&mut w), [I(1)]);
        // GetWeaponAttackRating, GetWeaponBaseDamage, GetWeaponArmorPenetration: the main hand's
        // CombatRating 2 and BaseDamage 7, no ArmourPenetration; the shield's nothing.
        assert_eq!(call(&mut w, &data, c, 693, &[O(c), I(1)]), [F(2.0)]);
        assert_eq!(call(&mut w, &data, c, 699, &[O(c), I(1)]), [I(7)]);
        assert_eq!(call(&mut w, &data, c, 703, &[O(c), O(c), I(1)]), [F(0.0)]);
        assert_eq!(call(&mut w, &data, c, 699, &[O(c), I(0)]), [I(0)]);
        let second = make(&mut w, "sword");
        equip(&mut w, second, 1);
        assert_eq!(style(&mut w), [I(2)]);
        call(&mut w, &data, c, 393, &[O(c), O(sword)]);
        assert_eq!(style(&mut w), [I(0)]);
        let great = make(&mut w, "greatsword");
        equip(&mut w, great, 0);
        assert_eq!(style(&mut w), [I(3)]);
        let bow = make(&mut w, "bow");
        equip(&mut w, bow, 0);
        assert_eq!(style(&mut w), [I(0)]);
        // The attack command's test of a ranged attack (sub-action 15's range): a bow in the main hand, its Range;
        // a melee weapon (whatever its Range column says), none.
        let range = |w: &mut World| {
            let mut f = Functions::new(w);
            f.data = Some(&data);
            f.ranged_attack_range(c)
        };
        assert_eq!(range(&mut w), Some(45.0));
        // Its projectile's prj_base row: the bow's arrows', none for a melee weapon.
        let projectile = |w: &mut World| {
            let mut f = Functions::new(w);
            f.data = Some(&data);
            f.weapon_projectile(c)
        };
        assert_eq!(projectile(&mut w), Some(1));
        equip(&mut w, great, 0);
        assert_eq!(projectile(&mut w), None);
        assert_eq!(range(&mut w), None);
        equip(&mut w, bow, 0);
        // Not a combat_humanoid (a dragon's tree): the recompute's gate fails and the style stays what it was.
        equip(&mut w, great, 0);
        assert_eq!(style(&mut w), [I(3)]);
        w.get_mut(c).unwrap().appearance = 4;
        equip(&mut w, sword, 0);
        assert_eq!(style(&mut w), [I(3)]);
        // A creature never given a style by the gate has 0 (construction).
        let dragon = creature(&mut w);
        w.get_mut(dragon).unwrap().appearance = 4;
        assert_eq!(call(&mut w, &data, dragon, 354, &[O(dragon)]), [I(0)]);
    }

    #[test]
    fn the_ammunition_slot_is_the_engines_and_gives_the_projectile() {
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        let make = |w: &mut World, base: i32| {
            let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, [0.0; 3]);
            let t = ItemTemplate {
                base_item: base,
                stack: 1,
                ..ItemTemplate::default()
            };
            w.get_mut(id).unwrap().item = Some(ItemData::of(&t));
            id
        };
        let projectile = |w: &mut World| {
            let mut f = Functions::new(w);
            f.data = Some(&data);
            f.weapon_projectile(c)
        };
        let equip = |w: &mut World, item, slot| {
            let mut f = Functions::new(w);
            f.data = Some(&data);
            f.equip(c, item, slot, -1)
        };
        let ammo_base = |w: &World| {
            w.get(c)
                .unwrap()
                .equipped
                .get(&SLOT_RANGEDAMMO)
                .map(|i| w.get(*i).unwrap().item.as_ref().unwrap().base_item)
        };
        // No ammunition and no weapon: no projectile.
        assert_eq!(projectile(&mut w), None);
        // A bow equipped fills slot 2 with its Ammo's base item, and its row is that item's, not the bow's own 9.
        let bow = make(&mut w, 19);
        assert!(equip(&mut w, bow, SLOT_MAIN));
        assert_eq!(ammo_base(&w), Some(27));
        assert_eq!(projectile(&mut w), Some(1));
        // The override wins, and only the main hand's.
        w.get_mut(bow)
            .unwrap()
            .locals
            .ints
            .insert("PROJECTILE_OVERRIDE".into(), 3);
        assert_eq!(projectile(&mut w), Some(3));
        w.get_mut(bow)
            .unwrap()
            .locals
            .ints
            .insert("PROJECTILE_OVERRIDE".into(), 0);
        assert_eq!(projectile(&mut w), Some(1));
        // The ammunition's ITEM_CRUST.
        let ammo = w.get(c).unwrap().equipped[&SLOT_RANGEDAMMO];
        w.get_mut(ammo).unwrap().locals.ints.insert("ITEM_CRUST".into(), 12);
        let crust = |w: &mut World| {
            let mut f = Functions::new(w);
            f.data = Some(&data);
            f.weapon_projectile_crust(c)
        };
        assert_eq!(crust(&mut w), 12);
        // No ammunition item, no projectile, whatever the override says.
        w.get_mut(bow)
            .unwrap()
            .locals
            .ints
            .insert("PROJECTILE_OVERRIDE".into(), 3);
        {
            let mut f = Functions::new(&mut w);
            f.data = Some(&data);
            f.unequip(ammo);
        }
        assert_eq!(projectile(&mut w), None);
        w.get_mut(bow)
            .unwrap()
            .locals
            .ints
            .insert("PROJECTILE_OVERRIDE".into(), 0);
        // A crossbow takes the same path; the bow's arrows do not stay.
        let crossbow = make(&mut w, 20);
        assert!(equip(&mut w, crossbow, SLOT_MAIN));
        assert_eq!(ammo_base(&w), Some(28));
        assert_eq!(projectile(&mut w), Some(2));
        // A staff's ammunition is its own, and a melee weapon clears it (the made item is destroyed).
        let staff = make(&mut w, 21);
        assert!(equip(&mut w, staff, SLOT_MAIN));
        assert_eq!(ammo_base(&w), Some(101));
        assert_eq!(projectile(&mut w), Some(6));
        let sword = make(&mut w, 2);
        assert!(equip(&mut w, sword, SLOT_MAIN));
        assert_eq!(ammo_base(&w), None);
        assert_eq!(projectile(&mut w), None);
        // A bow equipped into the other set made its ammunition there, and the switch keeps it.
        let bow2 = make(&mut w, 19);
        assert!(equip_in_set(&mut w, &data, c, bow2, 1));
        {
            let mut f = Functions::new(&mut w);
            f.data = Some(&data);
            f.switch_weapon_set(c, 1);
        }
        assert_eq!(ammo_base(&w), Some(27));
        assert_eq!(projectile(&mut w), Some(1));
        // An ability with Flags bit 0 flies the weapon's projectile, another its own.
        let row = |flags, projectile| crate::ability::AbilityRow {
            id: 1,
            ability_type: 1,
            cost: 0.0,
            target_type: 0,
            range: 1,
            speed: 0,
            conjure_anim: 0,
            cast_anim: 0,
            projectile,
            conjure_vfx: 0,
            crust: 0,
            flags,
        };
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert_eq!(f.ability_projectile(c, &row(1, 5)), 1);
        assert_eq!(f.ability_projectile(c, &row(0, 5)), 5);
    }

    #[test]
    fn made_ammunition_is_made_on_adds_spent_by_real_arrows_and_never_kept() {
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        let make = |w: &mut World, base: i32, stack: i32| {
            let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, [0.0; 3]);
            let t = ItemTemplate {
                base_item: base,
                stack,
                ..ItemTemplate::default()
            };
            w.get_mut(id).unwrap().item = Some(ItemData::of(&t));
            id
        };
        let run = |w: &mut World, op: &mut dyn FnMut(&mut Functions<'_>)| {
            let mut f = Functions::new(w);
            f.data = Some(&data);
            op(&mut f);
        };
        let ammo = |w: &World, set: i32| in_slot(w, c, SLOT_RANGEDAMMO, set);
        let bow = make(&mut w, 19, 1);
        run(&mut w, &mut |f| assert!(f.equip(c, bow, SLOT_MAIN, -1)));
        // An add of a launcher makes the ammunition, marked made.
        let made = ammo(&w, 0).unwrap();
        assert!(w.get(made).unwrap().item.as_ref().unwrap().made);
        // Not droppable (0x006A0750): a creature with a launcher it cannot drop has no loot for its body bag (#320).
        assert!(!w.get(made).unwrap().item.as_ref().unwrap().droppable);
        w.get_mut(bow).unwrap().item.as_mut().unwrap().droppable = false;
        assert!(!crate::combat::has_loot(&w, w.get(c).unwrap()));
        // Made ammunition raises no inventory event and is not used up by a shot.
        let queued = w.queue_len();
        run(&mut w, &mut |f| f.inventory_event(EVENT_INVENTORY_REMOVED, c, made));
        assert_eq!(w.queue_len(), queued);
        run(&mut w, &mut |f| f.shot_fired(c));
        assert_eq!(ammo(&w, 0), Some(made));
        // Real arrows over it: the made ones are destroyed, not packed; each shot spends one.
        let arrows = make(&mut w, 27, 2);
        run(&mut w, &mut |f| assert!(f.equip(c, arrows, SLOT_RANGEDAMMO, -1)));
        assert_eq!(ammo(&w, 0), Some(arrows));
        assert!(w.get(made).is_none());
        run(&mut w, &mut |f| f.shot_fired(c));
        assert_eq!(w.get(arrows).unwrap().item.as_ref().unwrap().stack, 1);
        assert_eq!(ammo(&w, 0), Some(arrows));
        // The last one deletes the stack and ammunition is made in its place.
        run(&mut w, &mut |f| f.shot_fired(c));
        assert!(w.get(arrows).is_none());
        let again = ammo(&w, 0).unwrap();
        assert!(w.get(again).unwrap().item.as_ref().unwrap().made);
        // Real arrows taken off go to the pack, and ammunition is made in their place.
        let more = make(&mut w, 27, 5);
        run(&mut w, &mut |f| assert!(f.equip(c, more, SLOT_RANGEDAMMO, -1)));
        run(&mut w, &mut |f| assert!(f.unequip(more)));
        assert!(w.get(c).unwrap().inventory.contains(&more));
        let third = ammo(&w, 0).unwrap();
        assert!(w.get(third).unwrap().item.as_ref().unwrap().made);
        // Made ammunition taken off directly is destroyed, never packed; a load makes it again.
        run(&mut w, &mut |f| assert!(f.unequip(third)));
        assert!(w.get(third).is_none());
        assert_eq!(ammo(&w, 0), None);
        assert!(!w.get(c).unwrap().inventory.contains(&third));
        run(&mut w, &mut |f| make_ammo(f, c));
        assert!(ammo(&w, 0).is_some_and(|a| w.get(a).unwrap().item.as_ref().unwrap().made));
        // A weapon set's switch adds and removes nothing: each set keeps its own made ammunition.
        let bow2 = make(&mut w, 20, 1);
        run(&mut w, &mut |f| assert!(f.equip(c, bow2, SLOT_MAIN, 1)));
        let (first, second) = (ammo(&w, 0).unwrap(), ammo(&w, 1).unwrap());
        assert_ne!(first, second);
        run(&mut w, &mut |f| f.switch_weapon_set(c, 1));
        assert_eq!(ammo(&w, 1), Some(second));
        run(&mut w, &mut |f| f.switch_weapon_set(c, 0));
        assert_eq!(ammo(&w, 0), Some(first));
        // The launcher taken off destroys its set's made ammunition.
        run(&mut w, &mut |f| assert!(f.unequip(bow)));
        assert!(w.get(first).is_none());
        assert_eq!(ammo(&w, 0), None);
        assert_eq!(ammo(&w, 1), Some(second));
    }

    fn equip_in_set(w: &mut World, data: &Tables, c: u32, item: u32, set: i32) -> bool {
        let mut f = Functions::new(w);
        f.data = Some(data);
        f.equip(c, item, SLOT_MAIN, set)
    }

    #[test]
    fn equipped_items_scaled_to_a_level() {
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        let boots_on = |w: &mut World, who: u32| {
            let made = call(
                w,
                &data,
                who,
                212,
                &[s("scaling_boots"), O(who), I(1), s(""), I(0), I(1)],
            );
            let [O(boots)] = made[..] else { panic!() };
            boots
        };
        let boots = boots_on(&mut w, c);
        let material = |w: &mut World| call(w, &data, c, 136, &[O(boots)]);
        // Not worn: not scaled (but ItemsScaled set).
        call(&mut w, &data, c, 386, &[O(c), I(1)]);
        assert_eq!(material(&mut w), [I(60)]);
        call(&mut w, &data, c, 392, &[O(c), O(boots), I(6), I(-1)]);
        assert!((armour(&w, c) - 0.9).abs() < 1e-6);
        // Level 2: column 0, Material1, material type 82, its armour 0.75; 3 to 5 Material2, 60
        // again; 22 Material8.
        call(&mut w, &data, c, 386, &[O(c), I(2)]);
        assert_eq!(material(&mut w), [I(82)]);
        assert!((armour(&w, c) - 0.75).abs() < 1e-6);
        call(&mut w, &data, c, 386, &[O(c), I(5)]);
        assert_eq!(material(&mut w), [I(60)]);
        assert!((armour(&w, c) - 0.9).abs() < 1e-6);
        call(&mut w, &data, c, 386, &[O(c), I(1)]);
        call(&mut w, &data, c, 386, &[O(c), I(22)]);
        assert_eq!(material(&mut w), [I(60)]);
        // Level 24 or more: the column past 7, nothing. Level 0 once scaled: nothing.
        call(&mut w, &data, c, 386, &[O(c), I(1)]);
        for level in [0, 24, 40] {
            call(&mut w, &data, c, 386, &[O(c), I(level)]);
            assert_eq!(material(&mut w), [I(82)]);
        }
        // Level -1: none with no AREA_ID; else the area's TargetLevel, 7 (Material3, 60 here).
        call(&mut w, &data, c, 386, &[O(c), I(-1)]);
        assert_eq!(material(&mut w), [I(82)]);
        let area = w.get(c).unwrap().area;
        w.get_mut(area).unwrap().locals.ints.insert("AREA_ID".into(), 54);
        call(&mut w, &data, c, 386, &[O(c), I(-1)]);
        assert_eq!(material(&mut w), [I(60)]);
        assert!((armour(&w, c) - 0.9).abs() < 1e-6);
        // A non-combatant is not scaled, nor a party member (the hero).
        call(&mut w, &data, c, 386, &[O(c), I(1)]);
        w.get_mut(c).unwrap().state.insert("combatant", 1);
        call(&mut w, &data, c, 386, &[O(c), I(5)]);
        assert_eq!(material(&mut w), [I(82)]);
        let hero = w.hero();
        let theirs = boots_on(&mut w, hero);
        call(&mut w, &data, hero, 392, &[O(hero), O(theirs), I(6), I(-1)]);
        call(&mut w, &data, hero, 386, &[O(hero), I(1)]);
        assert_eq!(call(&mut w, &data, hero, 136, &[O(theirs)]), [I(60)]);
        // An item whose base item does not show its material is not scaled.
        let mut plain = data;
        plain.ints.insert((BITM_BASE, "showmaterial".into(), 1), 0);
        let mut w2 = World::default();
        let c2 = creature(&mut w2);
        let made = call(
            &mut w2,
            &plain,
            c2,
            212,
            &[s("scaling_boots"), O(c2), I(1), s(""), I(0), I(1)],
        );
        let [O(b2)] = made[..] else { panic!() };
        call(&mut w2, &plain, c2, 392, &[O(c2), O(b2), I(6), I(-1)]);
        call(&mut w2, &plain, c2, 386, &[O(c2), I(1)]);
        assert_eq!(call(&mut w2, &plain, c2, 136, &[O(b2)]), [I(60)]);
    }
    fn willpower_effects(w: &World, c: u32) -> Vec<(i32, Vec<i32>, Vec<f32>)> {
        w.get(c)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.kind == 1012)
            .map(|e| (e.duration_type, e.ints.clone(), e.floats.clone()))
            .collect()
    }

    #[test]
    fn an_items_properties_come_from_its_template_and_are_applied_while_it_is_worn() {
        let data = Tables::new();
        let mut w = World::default();
        let c = creature(&mut w);
        let robe = call(
            &mut w,
            &data,
            c,
            212,
            &[s("wise_robe.uti"), O(c), I(1), s(""), I(0), I(1)],
        );
        let [O(robe)] = robe[..] else { panic!("{robe:?}") };
        // Kept as the template lists them: the second 1002 and the power-less 1003 are dropped.
        assert_eq!(call(&mut w, &data, c, 784, &[O(robe), I(1002), I(0)]), [I(2)]);
        assert_eq!(call(&mut w, &data, c, 784, &[O(robe), I(1003), I(0)]), [I(0)]);
        let Value::Array(_, ids) = call(&mut w, &data, c, 316, &[O(robe), I(0)]).remove(0) else {
            panic!()
        };
        assert_eq!(ids, [I(1002), I(4001)]);
        // In the backpack: nothing on the wearer.
        assert!(willpower_effects(&w, c).is_empty());
        // Worn: the passive row's effect (an EQUIPPED modify property: 2 power of 1 per power on property 3), not
        // the on-hit row's; its id kept on the item.
        assert_eq!(call(&mut w, &data, c, 392, &[O(c), O(robe), I(255), I(-1)]), [I(1)]);
        assert_eq!(willpower_effects(&w, c), [(4, vec![3, 0], vec![2.0, 0.0])]);
        let kept = w
            .get(robe)
            .unwrap()
            .item
            .as_ref()
            .unwrap()
            .props
            .property_effects
            .clone();
        assert_eq!(kept.len(), 2);
        assert!(kept[0] > 0 && kept[1] == -1);
        assert_eq!(w.get(c).unwrap().effects[0].id, kept[0]);
        // Taken off: the effect off, the property still the item's.
        assert_eq!(call(&mut w, &data, c, 393, &[O(c), O(robe)]), [I(1)]);
        assert!(willpower_effects(&w, c).is_empty());
        assert_eq!(call(&mut w, &data, c, 784, &[O(robe), I(1002), I(0)]), [I(2)]);
        // AddItemProperty on a worn item applies it at once; an existing one keeps its power; RemoveItemProperty
        // takes it off again.
        call(&mut w, &data, c, 392, &[O(c), O(robe), I(255), I(-1)]);
        call(&mut w, &data, c, 303, &[O(robe), I(1002), I(9)]);
        assert_eq!(call(&mut w, &data, c, 784, &[O(robe), I(1002), I(0)]), [I(2)]);
        call(&mut w, &data, c, 304, &[O(robe), I(1002)]);
        assert!(willpower_effects(&w, c).is_empty());
        assert_eq!(call(&mut w, &data, c, 784, &[O(robe), I(1002), I(0)]), [I(0)]);
        call(&mut w, &data, c, 303, &[O(robe), I(1002), I(3)]);
        assert_eq!(willpower_effects(&w, c), [(4, vec![3, 0], vec![3.0, 0.0])]);
        // A power or id not above 0 adds nothing.
        call(&mut w, &data, c, 303, &[O(robe), I(0), I(1)]);
        call(&mut w, &data, c, 303, &[O(robe), I(1003), I(0)]);
        assert_eq!(call(&mut w, &data, c, 784, &[O(robe), I(1003), I(0)]), [I(0)]);
    }
    #[test]
    fn a_landed_blow_raises_the_on_hit_event_of_the_weapon_and_the_targets_chest() {
        let data = Tables::new();
        let mut w = World::default();
        let (c, d) = (creature(&mut w), creature(&mut w));
        let wear = |w: &mut World, who, resref: &str, slot| {
            let item = call(w, &data, who, 212, &[s(resref), O(who), I(1), s(""), I(0), I(1)]);
            let [O(item)] = item[..] else { panic!("{item:?}") };
            call(w, &data, who, 392, &[O(who), O(item), I(slot), I(-1)]);
            item
        };
        let sword = wear(&mut w, c, "sword.uti", 0);
        let robe = wear(&mut w, d, "wise_robe.uti", 4);
        // The sword has no on-hit property yet: AddItemProperty(sword, 4001, 3) gives it one (a worn item's passives
        // are not touched).
        call(&mut w, &data, c, 303, &[O(sword), I(4001), I(3)]);
        let hand = |result| crate::attack::Hand {
            result,
            target: d,
            effect: 1,
        };
        let swing = |hands: [crate::attack::Hand; 2]| crate::attack::Swing {
            hands,
            duration: None,
            aim_loop: None,
            left: false,
        };
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        // A miss raises nothing (the inventory events of the setup are drained first).
        f.world.take_due_events_for_test();
        landed_blow(&mut f, c, d, &swing([hand(3), hand(0)]), false);
        assert_eq!(f.world.waiting(), 0);
        // A hit: the sword's 4001 (power 3) for the attacker, the robe's 4001 (power 1) for the struck creature as
        // both attacker and target.
        landed_blow(&mut f, c, d, &swing([hand(1), hand(0)]), false);
        // The event is addressed to the item (0x00758180: receiver and sender the item), its creator the attacker for a
        // weapon and the struck creature for the armour, its target field the struck creature (0x00757FC0).
        let mut events = Vec::new();
        for (to, e) in f.world.take_due_for_test() {
            events.push((to, e.kind, e.creator, e.target, e.objects, e.ints));
        }
        events.sort();
        let mut expected = vec![
            (sword, EVENT_ITEM_ONHIT, c, d, vec![c, sword], vec![4001, 3, 0]),
            (robe, EVENT_ITEM_ONHIT, d, d, vec![d, robe], vec![4001, 1, 0]),
        ];
        expected.sort();
        assert_eq!(events, expected);
        // A swing whose animation name has "|Left" strikes with the off hand's weapon, not the main hand's.
        let dagger = wear(f.world, c, "sword.uti", crate::items::SLOT_OFFHAND);
        call(f.world, &data, c, 303, &[O(dagger), I(4001), I(2)]);
        f.world.take_due_events_for_test();
        let mut left = swing([hand(1), hand(0)]);
        left.left = true;
        landed_blow(&mut f, c, d, &left, false);
        let items: Vec<u32> = f.world.take_due_for_test().into_iter().map(|(to, _)| to).collect();
        assert!(items.contains(&dagger) && !items.contains(&sword), "{items:?}");
    }

    /// A creature, its script set (so an EQUIP or UNEQUIP it is sent is tried and, with no scripts here, logged:
    /// `event <kind> of <id>`), and a maker of items by base item.
    fn rigged(data: &Tables) -> (World, u32) {
        let _ = data;
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().script = "creature_core".into();
        (w, c)
    }

    fn made(w: &mut World, base: i32) -> u32 {
        let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, [0.0; 3]);
        let t = ItemTemplate {
            base_item: base,
            stack: 1,
            ..ItemTemplate::default()
        };
        w.get_mut(id).unwrap().item = Some(ItemData::of(&t));
        id
    }

    fn sent(log: &[String], kind: i32, c: u32) -> usize {
        log.iter()
            .filter(|l| l.starts_with(&format!("event {kind} of {c}:")))
            .count()
    }

    #[test]
    fn two_handed_is_equippable_slots_exactly_one() {
        // 0x00A664C0: EquippableSlots == 1, no Type test.
        let mut data = Tables::new();
        for (base, slots, kind) in [(22, 3, 5), (23, 1, 3), (24, 8192, 2)] {
            data.ints.insert((BITM_BASE, "equippableslots".into(), base), slots);
            data.ints.insert((BITM_BASE, "type".into(), base), kind);
        }
        let (mut w, _) = rigged(&data);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        // A greatsword (1, melee), a shortbow (1, ranged), a shield whose slots word is 1 (no Type test): two-handed.
        // A longsword (3), a staff with slots 3 and a word of 8192: not, whatever the Type.
        for (base, two) in [(5, true), (19, true), (23, true), (2, false), (22, false), (24, false)] {
            let item = f.world.add(ObjectType::Item, "i", "i", OBJECT_INVALID, [0.0; 3]);
            f.world.get_mut(item).unwrap().item = Some(ItemData::of(&ItemTemplate {
                base_item: base,
                stack: 1,
                ..ItemTemplate::default()
            }));
            assert_eq!(f.two_handed(item), two, "base {base}");
        }
    }

    #[test]
    fn an_equip_into_another_set_has_no_stats_and_no_event_and_minus_one_is_the_active_set() {
        // Equipment's add callback (0x00797D10) acts for the active set only; set -1 is the active one (0x00797AA0).
        let data = Tables::new();
        let (mut w, c) = rigged(&data);
        let sword = made(&mut w, 2);
        let other = made(&mut w, 2);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, sword, SLOT_MAIN, 1));
        assert_eq!(sent(&f.log, 11, c), 0);
        assert!(f.world.get(c).unwrap().equipped.is_empty());
        assert_eq!(f.world.get(c).unwrap().weapon_sets.get(&(1, SLOT_MAIN)), Some(&sword));
        assert!(f.item(sword).unwrap().applied.is_empty());
        // Taken out again: no UNEQUIP either.
        f.take_item(sword);
        assert_eq!(sent(&f.log, 12, c), 0);
        // -1: the active set, EQUIP at once.
        assert!(f.equip(c, other, SLOT_MAIN, -1));
        assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&other));
        assert_eq!(sent(&f.log, 11, c), 1);
    }

    #[test]
    fn a_stow_raises_removed_and_added_and_unequips_the_active_sets_items_only() {
        // StoreFollowerInventory (0x00638EB0) sets flag 0x100 alone: REMOVED and ADDED are raised per item
        // (silenced by 0x2 alone); UNEQUIP only for the active set (the remove callback, 0x00797E20).
        let data = Tables::new();
        let (mut w, c) = rigged(&data);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), [0.0; 3]);
        let active = made(&mut w, 2);
        let waiting = made(&mut w, 6);
        let carried = made(&mut w, 2);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, active, SLOT_MAIN, -1));
        assert!(f.equip(c, waiting, SLOT_OFFHAND, 1));
        f.put_in(c, carried);
        f.log.clear();
        let before = f.log.len();
        assert_eq!(before, 0);
        f.stow(active, chest);
        assert_eq!(sent(&f.log, 12, c), 1);
        f.stow(waiting, chest);
        f.stow(carried, chest);
        assert_eq!(sent(&f.log, 12, c), 1);
        let mut kinds = Vec::new();
        while let Some((to, q)) = f.world.next_due_to() {
            kinds.push((q.event.kind, to));
        }
        assert_eq!(kinds.iter().filter(|k| k.0 == EVENT_INVENTORY_REMOVED).count(), 3);
        assert_eq!(
            kinds
                .iter()
                .filter(|k| k.0 == EVENT_INVENTORY_ADDED && k.1 == chest)
                .count(),
            3
        );
        assert_eq!(f.world.get(chest).unwrap().inventory.len(), 3);
    }

    #[test]
    fn a_weapon_set_switch_unequips_each_old_item() {
        // 0x007977D0 phase 1: the old set's items out of their slots, an UNEQUIP each.
        let data = Tables::new();
        let (mut w, c) = rigged(&data);
        let sword = made(&mut w, 2);
        let shield = made(&mut w, 6);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, sword, SLOT_MAIN, -1));
        assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
        f.log.clear();
        f.switch_weapon_set(c, 1);
        assert_eq!(sent(&f.log, 12, c), 2);
        assert!(f.world.get(c).unwrap().equipped.is_empty());
        assert_eq!(f.world.get(c).unwrap().weapon_sets.get(&(0, SLOT_MAIN)), Some(&sword));
    }

    #[test]
    fn a_weapon_set_switch_equips_each_new_item_before_the_set_turns() {
        // 0x007977D0 phase 2: the new set's items are equipped with set -1 (0x007F4E70's key), so the add callback
        // 0x00797D10 runs the on-equip 0x006C16E0 for each (an EQUIP); the active set is set after (0x00797A6B).
        let data = Tables::new();
        let (mut w, c) = rigged(&data);
        let sword = made(&mut w, 2);
        let shield = made(&mut w, 6);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, sword, SLOT_MAIN, 1));
        assert!(f.equip(c, shield, SLOT_OFFHAND, 1));
        f.log.clear();
        f.switch_weapon_set(c, 1);
        assert_eq!(sent(&f.log, EVENT_EQUIP, c), 2);
        assert_eq!(active_set(f.world, c), 1);
        assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&sword));
        f.log.clear();
        f.switch_weapon_set(c, 0);
        assert_eq!(sent(&f.log, EVENT_EQUIP, c), 0);
        assert_eq!(sent(&f.log, EVENT_UNEQUIP, c), 2);
    }

    #[test]
    fn a_corpse_with_loot_in_its_bag_keeps_its_weapon_style_through_an_unequip() {
        // 0x006AB100: dead and a body bag (+0x790) with loot or items skips the recompute (0x006C1A6F).
        let data = Tables::new();
        let (mut w, c) = rigged(&data);
        let bag = w.add(ObjectType::Placeable, "bag", "bag", w.module(), [0.0; 3]);
        let sword = made(&mut w, 2);
        w.get_mut(sword).unwrap().item.as_mut().unwrap().droppable = false;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, sword, SLOT_MAIN, -1));
        assert_eq!(f.weapon_style(c), 1);
        // Dead, a bag with nothing in it and nothing to loot: it recomputes.
        f.world.set_dead_for_test(c, true);
        f.world.get_mut(c).unwrap().state.insert("body_bag", bag as i32);
        assert!(f.unequip(sword));
        assert_eq!(f.weapon_style(c), 0);
        // With an item in the bag the style is kept until a recompute that is not skipped.
        assert!(f.equip(c, sword, SLOT_MAIN, -1));
        assert_eq!(f.weapon_style(c), 1);
        let loot = made(f.world, 2);
        f.put_in(bag, loot);
        assert!(f.unequip(sword));
        assert_eq!(f.weapon_style(c), 1);
        // A living creature recomputes whatever the bag holds.
        f.world.set_dead_for_test(c, false);
        assert!(f.equip(c, sword, SLOT_MAIN, -1));
        assert!(f.unequip(sword));
        assert_eq!(f.weapon_style(c), 0);
    }

    #[test]
    fn a_load_works_the_style_out_as_the_on_equip_of_the_active_sets_items() {
        // 0x00797F70: the active set first, then the items; the style is not saved (ITEMS.md, a9c9692).
        let data = Tables::new();
        let (mut w, c) = rigged(&data);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        let saved = |resref: &str| SavedItem {
            resref: resref.into(),
            stack: 1,
            ..SavedItem::default()
        };
        // A stowed set's sword (set 1, the active set 0): no on-equip, no style.
        restore_item(
            &mut f,
            c,
            &saved("sword"),
            Holding::Slot {
                slot: SLOT_MAIN,
                set: 1,
            },
        );
        assert_eq!(f.weapon_style(c), 0);
        // The active set's: its on-equip works it out.
        restore_item(
            &mut f,
            c,
            &saved("sword"),
            Holding::Slot {
                slot: SLOT_MAIN,
                set: 0,
            },
        );
        assert_eq!(f.weapon_style(c), 1);
        restore_item(
            &mut f,
            c,
            &saved("sword"),
            Holding::Slot {
                slot: SLOT_OFFHAND,
                set: 0,
            },
        );
        assert_eq!(f.weapon_style(c), 2);
    }

    #[test]
    fn every_appearance_change_works_the_style_out_again() {
        // SetAppearance 0x006C1400 -> 0x006BDC70 -> 0x006B8D40 (ITEMS.md:578): a creature whose appearance failed the
        // gate while its sword was equipped has the sword's style once the appearance is a humanoid's.
        let mut data = Tables::new();
        data.strings.insert(
            (TABLE_APPEARANCE, "combatmodeltree".into(), 1),
            "combat_humanoid.anb".into(),
        );
        let (mut w, c) = rigged(&data);
        w.get_mut(c).unwrap().appearance = 4;
        let sword = made(&mut w, 2);
        {
            let mut f = Functions::new(&mut w);
            f.data = Some(&data);
            assert!(f.equip(c, sword, SLOT_MAIN, -1));
            assert_eq!(f.weapon_style(c), 0);
        }
        let style = |w: &mut World| w.get(c).unwrap().state.get("weapon_style").copied().unwrap_or(0);
        // SetAppearanceType (178) to a humanoid row.
        call(&mut w, &data, c, 178, &[O(c), I(1), I(0)]);
        assert_eq!(style(&mut w), 1);
        // Gender (264) and race (270): nothing for the value it has, the recompute for another.
        w.get_mut(c).unwrap().appearance = 4;
        call(&mut w, &data, c, 264, &[O(c), I(1)]);
        assert_eq!(style(&mut w), 1);
        w.get_mut(c).unwrap().appearance = 0;
        w.get_mut(c).unwrap().state.insert("weapon_style", 0);
        call(&mut w, &data, c, 264, &[O(c), I(2)]);
        assert_eq!(style(&mut w), 1);
        w.get_mut(c).unwrap().state.insert("weapon_style", 0);
        call(&mut w, &data, c, 270, &[O(c), I(3)]);
        assert_eq!(style(&mut w), 1);
        // SetItemMaterialType (137) and SetItemHeraldry (172) of a worn item.
        w.get_mut(c).unwrap().state.insert("weapon_style", 0);
        call(&mut w, &data, c, 172, &[O(sword), I(0x1_05)]);
        assert_eq!(style(&mut w), 1);
        assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().heraldry, 5);
        w.get_mut(c).unwrap().state.insert("weapon_style", 0);
        call(&mut w, &data, c, 137, &[O(sword), I(2)]);
        assert_eq!(style(&mut w), 1);
        // An unworn item's does not.
        let spare = made(&mut w, 2);
        w.get_mut(c).unwrap().state.insert("weapon_style", 0);
        call(&mut w, &data, c, 172, &[O(spare), I(3)]);
        assert_eq!(style(&mut w), 0);
    }

    #[test]
    fn a_rune_goes_into_an_empty_slot_and_back_to_the_party() {
        let mut data = Tables::new();
        // A steel longsword: bitm_base's RuneCount 0, materialrules' 2 at its material (60 -> 2).
        data.ints.insert((BITM_BASE, "runecount".into(), 2), 0);
        data.ints.insert((MATERIAL_RULES, "runecount".into(), 2), 2);
        // A material materialtypes does not list reads row 0, given one slot here.
        data.ints.insert((MATERIAL_RULES, "runecount".into(), 0), 1);
        let mut w = World::default();
        let hero = w.hero();
        let party = w.party();
        let sword = w.add(ObjectType::Item, "sword", "sword", OBJECT_INVALID, [0.0; 3]);
        let rune = w.add(ObjectType::Item, "rune", "rune", OBJECT_INVALID, [0.0; 3]);
        for (id, base, material) in [(sword, 2, 60), (rune, 102, 0)] {
            w.get_mut(id).unwrap().item = Some(ItemData::of(&ItemTemplate {
                base_item: base,
                material,
                ..ItemTemplate::default()
            }));
        }
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        // Without ITEM_RUNE_ENABLED, no slot.
        f.fit_runes(sword);
        assert!(f.item(sword).unwrap().runes.is_empty());
        f.world
            .get_mut(sword)
            .unwrap()
            .locals
            .ints
            .insert(crate::runes::RUNE_ENABLED.into(), 1);
        f.fit_runes(sword);
        assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID; 2]);
        f.put_in(hero, rune);
        assert!(f.world.backpack(party).contains(&rune));
        assert!(crate::runes::attach_rune(&mut f, sword, rune, 1));
        assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID, rune]);
        assert!(!f.world.backpack(party).contains(&rune));
        // A filled slot, or one past the count, takes none.
        assert!(!crate::runes::attach_rune(&mut f, sword, rune, 1));
        assert!(!crate::runes::attach_rune(&mut f, sword, rune, 2));
        assert!(!crate::runes::detach_rune(&mut f, sword, 0));
        let queued = f.world.queue_len();
        assert!(crate::runes::detach_rune(&mut f, sword, 1));
        assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID; 2]);
        assert!(f.world.backpack(party).contains(&rune));
        // The add under the flags 0x14 (0x00759C60): no "Items received" alert, the flags put back, INVENTORY_ADDED
        // queued to the party and the controlled creature (0x006313A0 tests 0x2 alone for those).
        assert!(!crate::party::take_items_alert(f.world), "no items alert");
        assert_eq!(f.world.inventory_flags, 0);
        assert_eq!(f.world.queue_len(), queued + 2);
        // A material with fewer slots destroys the runes past them.
        assert!(crate::runes::attach_rune(&mut f, sword, rune, 1));
        f.set_material(sword, 61);
        assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID]);
        assert!(f.world.get(rune).is_none());
    }
}
