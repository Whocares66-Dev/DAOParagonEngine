//! Item stats, slot lookups, weapon-set queries, and item lifecycle helpers.

use std::borrow::Cow;

use super::{ADD_ITEM_TO, DELIVER_NOW, ItemData, SETS, SLOT_MAIN, SLOT_OFFHAND, equipment, inventory};
use crate::game::Game;
use crate::tables::{bitm_base, itemstatdefines, itemstats, materialrules, materialtypes};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::MODIFIER;
use crate::world::state::object::ObjectType;

/// The factor a stat is counted with where its material's rule gives none, or one at or below 0
/// (`ForScript_GetItemStat` 0x00753CE0; `CCCreatureStats::ApplyItemStats` 0x0071B3C0, `FCOMP` at 0x0071B573).
const NO_FACTOR: f32 = 1.0;

/// Shipped itemstatdefines row ids when a `Data` fixture reports no row count.
const DEFAULT_STAT_IDS: [i32; 13] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/// `CItem::GetInventorySize` (0x00A66570): the base item's slot width and height in the inventory's grid.
pub fn get_inventory_size(tables: &dyn Data, base_item: i32) -> [i32; 2] {
    [
        bitm_base::inv_slot_width(tables, base_item),
        bitm_base::inv_slot_height(tables, base_item),
    ]
}

/// `ItemLocation::AddItemTo` (0x00762B90): the item placed in `to`'s inventory with the global item flags |= 8 around
/// the add ([`ADD_ITEM_TO`], read by no rule ported), so an item that can stack merges onto what is there. No `can_add`
/// test of its own: the caller's flags say (0x10 skips it); what does not fit is placed. The store's close (0x007EC8B0)
/// adds each item it took out so, under the flags 0x10 (its calls at 0x007ECD6D and 0x007ECE33).
pub(crate) fn add_item_to(game: &mut Game<'_>, item: u32, to: u32) -> bool {
    inventory::with_flags(game, ADD_ITEM_TO, |game| inventory::add_item(game, item, to))
}

/// `CCItem::EventHandler` (0x00753B10), the item's own part of the engine's destroy event 0xB: a destroyable item that
/// has a possessor is first taken from it (`ForScript_RemoveItem(item, -1)` 0x00762100: UNEQUIP where it was worn,
/// INVENTORY_REMOVED to its holder), and only then does `CCObject::EventHandler` (0x00698A50) destroy it
/// (`World::next_due_event`). The caller has made the destroyable test.
pub(crate) fn remove_before_destroy(world: &mut World, item: u32) {
    if world.get(item).is_some_and(|o| o.kind == ObjectType::Item) {
        world.with_installed_tables(|f| inventory::take_item(f, item));
    }
}

/// Values collected before item operations that can mutate the source. Only entries past N allocate.
pub(super) struct Snapshot<T: Copy, const N: usize> {
    inline: [T; N],
    len: usize,
    overflow: Vec<T>,
}

impl<T: Copy, const N: usize> Snapshot<T, N> {
    pub(super) fn new(inline: [T; N]) -> Self {
        Self {
            inline,
            len: 0,
            overflow: Vec::new(),
        }
    }

    pub(super) fn push(&mut self, value: T) {
        if self.len < N {
            self.inline[self.len] = value;
            self.len += 1;
        } else {
            self.overflow.push(value);
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = T> + '_ {
        self.inline[..self.len].iter().chain(&self.overflow).copied()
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
    if !worn || world.properties(item.owner).is_none() {
        return;
    }
    let mut modifiers = Snapshot::new([(0, 0.0); 16]);
    world.with_tables(|d| {
        if let Some(d) = d {
            for_each_stat(d, item.base_item, item.material, |p, v| modifiers.push((p, v)));
        }
    });
    let Some(owner) = world.properties_mut(item.owner) else {
        return;
    };
    for (p, v) in modifiers.iter() {
        owner.add(p, MODIFIER, -v);
    }
}

/// A creature's active weapon set (`SwitchWeaponSet`'s, combat.rs), 0 until switched.
pub(crate) fn active_set(world: &World, creature: u32) -> i32 {
    world.creature(creature).map_or(0, |o| o.gear.active_weapon_set)
}

/// A creature's weapon set switched as `CommandSwitchWeaponSet`'s sub-action 22 does it (the handler
/// `CSSubActionHandler::SwitchWeaponSet` 0x007A1ED0, which does nothing, -3, for an owner that is not a creature, else
/// `CCCreature::ForScript_SwitchWeaponSet` 0x006A8FA0, commands.md): -1 the next set after the active one, a set past
/// the creature's two (compared unsigned) nothing. With the caller's scripts and tables, so the switch's UNEQUIP and
/// EQUIP reach the creature's script: player_core's handlers take a conditioned mode off and put the item set's bonus
/// on (#321).
pub fn switch_weapon_set(game: &mut Game<'_>, creature: u32, set: i32) {
    let next = if set == -1 {
        (active_set(game.world, creature) + 1) % SETS
    } else {
        set
    };
    if (next as u32) < SETS as u32 {
        equipment::switch_weapon_set(game, creature, next);
    }
}

/// The set a set number names: a number not below the count (-1 included) is the active set (the lookup 0x00797C00,
/// `Equipment` 0x00797AA0).
pub(super) fn resolve_set(world: &World, creature: u32, set: i32) -> i32 {
    if (0..SETS).contains(&set) {
        set
    } else {
        active_set(world, creature)
    }
}

/// What an object holds in a slot of a weapon set, `Equipment::GetItemAt` (0x00797C00): a set not below the count
/// (compared unsigned, -1 included, 0x00797C13) is the active one (+0x10, 0x00797C18); the active set's slots are the
/// live ones (+0x24, `ItemLocation::GetItemAt` at 0x00797C2F), any other set's are that set's own storage (+0x48,
/// `SlotItemLocation::ItemIn` at 0x00797C5E), which has the three weapon slots alone (`EquipmentSet` 0x0080D390), so
/// any other slot of it holds nothing.
pub(super) fn in_slot(world: &World, creature: u32, slot: i32, set: i32) -> Option<u32> {
    let o = world.holdings(creature)?;
    if set == active_set(world, creature) || !(0..SETS).contains(&set) {
        o.equipped.get(&slot).copied()
    } else {
        o.weapon_sets.get(&(set, slot)).copied()
    }
}

/// What a creature holds in its active set's main and off hands, each by bitm_base's `Type` and whether its
/// `EquippableSlots` is 1, the main hand's bit alone (`CItem::IsTwoHanded`, 0x00A664C0); none for an empty hand. Over
/// the world and the tables alone.
fn hands_of(world: &World, tables: &dyn Data, creature: u32) -> (Option<(i32, bool)>, Option<(i32, bool)>) {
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

/// `GetItemStat` (`ForScript_GetItemStat` 0x00753CE0): itemstats at the base item's row, the stat's column
/// (itemstatdefines' Label, the column `CCItem::GetStatColumnHash` 0x007530A0 names: the Label lowercased), times
/// materialrules at the material's row (materialtypes' Material) and the same column; a multiplier of 0 or less, or
/// none, counts as 1.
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

/// `CCItem::GetMaterialTypeMaterial` (0x00753C90): the materialrules row of an item's material, materialtypes'
/// `Material`; 0 where the row or the cell is absent (the local is 0 before the read). Its callers' material rule:
/// the requirements (`CCItem::GetRequirement` 0x00755270), the rune slots (`CCItem::GetRuneSlotCount` 0x00753D90),
/// `ForScript_GetItemStat` 0x00753CE0 and `CCCreatureStats::ApplyItemStats` 0x0071B3C0, which read the cell holding 0
/// too. `CCItem::RecalculateCost` 0x00755430 holds 1 (worth.rs).
pub(crate) fn material_type_material(tables: &dyn Data, material_type: i32) -> i32 {
    materialtypes::material(tables, material_type).unwrap_or(0)
}

/// Walks each stat an item adds to its wearer's properties at the scale 1 (`CCCreatureStats::ApplyItemStats`
/// 0x0071B3C0), invoking `f(property, amount)` in row order without allocating an intermediate `Vec`.
pub(in crate::game::items) fn for_each_stat(
    tables: &dyn Data,
    base_item: i32,
    material_type: i32,
    mut f: impl FnMut(i32, f32),
) {
    let ids = itemstatdefines::ids(tables);
    let ids = ids.as_deref().unwrap_or(&DEFAULT_STAT_IDS);
    let material = material_type_material(tables, material_type);
    for &stat in ids {
        let property = itemstatdefines::creature_prop(tables, stat);
        if property == 0 {
            continue;
        }
        let mut label = itemstatdefines::label(tables, stat);
        label.make_ascii_lowercase();
        let value = itemstats::stat(tables, &label, base_item);
        let factor = materialrules::stat(tables, &label, material);
        let factor = if factor <= 0.0 { NO_FACTOR } else { factor };
        f(property, factor * value);
    }
}

/// The stats an item adds to its wearer's properties at the scale 1, as `CCCreatureStats::ApplyItemStats` (0x0071B3C0)
/// works them out: by (property, amount), one for each itemstatdefines row (in row order) whose CreatureProp is not 0
/// (`JZ` at 0x0071B4D2: a negative one counts), an amount of 0 kept (its `AddModifier` is made all the same). The
/// amount is itemstats at the base item's row, the column the row's Label lowercased names (0 where it cannot be read,
/// or the row has no Label), times materialrules at the row of materialtypes' Material for the item's material (0 where
/// it cannot be read, and row 0 is asked too: no test of it, unlike `GetItemStat`'s) and the same column: a multiplier
/// that cannot be read is 1 (stored before the read, 0x0071B555), and one at or below 0 is made 1 (`FCOMP`, `TEST AH,1`
/// at 0x0071B573).
///
/// The rows are the table's own, by index (its count, slot +0x14 at 0x0071B474). The exe ends the call where any of the
/// four tables is missing (0x0071B449..0x0071B467), which the install never is; a `Data` that answers no row count (not
/// the install's) is asked for rows 0 to 12 instead, the shipped itemstatdefines' ids.
#[cfg(test)]
pub(crate) fn stats_of(tables: &dyn Data, base_item: i32, material_type: i32) -> Vec<(i32, f32)> {
    let mut stats = Vec::new();
    for_each_stat(tables, base_item, material_type, |p, v| stats.push((p, v)));
    stats
}

/// Gives a placeable its template's items as its load does: the template's `ItemList` read by the same
/// list loader as a creature's backpack (0x00761ec0, called from `CCPlaceable`'s load of a GFF struct,
/// 0x007503a0, whose own StackSize, Droppable and Stealable the item takes; `inventory::add_listed`), before its SPAWN.
/// Nothing is cleared first (the list loader only appends). A load from a save does not call this: the save's inventory
/// is the placeable's. `utp` is the template's resref, with or without ".utp". The interactive byte is as it was before
/// the items (`CCPlaceable::ReadFields` 0x00750370 keeps +0x42C around `LoadItemsFromTemplate`), though each item's add
/// makes the placeable interactive.
pub fn give_placeable_items(game: &mut Game<'_>, placeable: u32, utp: &str) {
    if game
        .world
        .get(placeable)
        .is_none_or(|o| o.kind != ObjectType::Placeable)
    {
        return;
    }
    let kept = game.world.standing(placeable).map(|o| o.interaction.interactive);
    let utp: Cow<'_, str> = if utp.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(utp.to_ascii_lowercase())
    } else {
        Cow::Borrowed(utp)
    };
    for entry in game.tables.placeable_items(utp.strip_suffix(".utp").unwrap_or(&utp)) {
        inventory::add_listed(game, placeable, &entry);
    }
    if let (Some(kept), Some(o)) = (kept, game.world.standing_mut(placeable)) {
        o.interaction.interactive = kept;
    }
}

/// Ammunition made again for a creature's weapon sets where a load restored its equipment (made ammunition is never
/// saved): the ammunition step of every add to the equipment (`Equipment::OnItemAdded` 0x00797D10), for each set's
/// items.
pub fn make_ammo(game: &mut Game<'_>, creature: u32) {
    for set in 0..SETS {
        equipment::default_ammo(game, creature, set);
    }
}

/// `GUI.SelectedChar.DropItem <item>`: the item out of whoever holds it and destroyed (the panel's destroy;
/// `CCCreature::HandleMessage_DropItemMessage` 0x006A72E0): `ForScript_RemoveItem(item, -1)` with the global flag 0x400
/// set, so its INVENTORY_REMOVED and UNEQUIP are delivered at once. The store's sale and purchase destroy an item the
/// same way.
pub fn destroy_item(game: &mut Game<'_>, item: u32) {
    inventory::with_flags(game, DELIVER_NOW, |game| {
        inventory::take_item(game, item);
        // The handler's own `delete` (0x006A7391): the one removal that does not queue the item's destroy.
        _ = game.world.destroy(item);
    });
}

#[test]
fn snapshot_preserves_order_and_duplicates_across_the_inline_limit() {
    let mut ids = Snapshot::new([0; 4]);
    assert_eq!(ids.iter().next(), None);
    for id in [7, 3, 7, 2] {
        ids.push(id);
    }
    assert!(ids.iter().eq([7, 3, 7, 2]));
    assert_eq!(ids.overflow.capacity(), 0);
    ids.push(3);
    assert_eq!(ids.overflow, [3]);
    assert!(ids.iter().eq([7, 3, 7, 2, 3]));
}
