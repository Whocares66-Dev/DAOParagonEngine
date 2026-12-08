use super::super::{SLOT_BITE, SLOT_INVALID, SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO, active_set, in_slot};
use super::ammunition::is_made;
use super::{EQUIP_NO, EQUIP_OK, EQUIP_UNUSABLE, EQUIPMENT_SLOTS, HEAVY_OFF_HAND_ABILITY};
use crate::game::Game;
use crate::game::items::can_use;
use crate::game::party::membership;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::bitm_base;
use crate::world::World;
use crate::world::game::Data;

/// Whether an item is two-handed: its bitm_base `EquippableSlots` is exactly 1, the main hand's
/// bit alone, with no test of `Type` (`0x00A664C0`: the column at `0x00A66440` against
/// `0x00A66470(0)`, DAOLib dev/ITEMS.md, "Read for DAOParagonEngine #169 (items)"). A bow,
/// crossbow, greatsword, maul and battleaxe are; a staff whose slots word is 3 is not.
pub(in crate::game::items) fn two_handed(world: &World, tables: &dyn Data, item: u32) -> bool {
    // A method of the item (`CItem::IsTwoHanded`): no item is not two-handed.
    let Some(item) = world.item(item) else {
        return false;
    };
    bitm_base::equippable_slots(tables, item.base_item) == 1
}

/// `CItem::IsHeavyOneHanded` (0x00A664E0): fits the main hand and the off hand alone (`EquippableSlots` is the
/// mask of slot 0 and slot 1) and has bitm_base's `IsHeavy` (hash 0x89DE51F1) non-zero.
fn heavy_one_handed(world: &World, tables: &dyn Data, item: u32) -> bool {
    // A method of the item (`CItem::IsHeavyOneHanded`): no item is not heavy.
    let Some(item) = world.item(item) else {
        return false;
    };
    bitm_base::equippable_slots(tables, item.base_item) == 1 << SLOT_MAIN | 1 << SLOT_OFFHAND
        && bitm_base::is_heavy(tables, item.base_item) != 0
}

/// `CCCreature::CanEquipItemInSlot` (0x006AF630; DAOLib dev/ITEMS.md), the test of the equipment's `CanAdd`
/// (0x007970D0), of `FindLocationFor` (0x00797EC0) and of a template's `Equip_ItemList` (`LoadEquipItemList`
/// 0x006BCD40): `EQUIP_NO` (0) where the slot is 255 or its bit (`1 << (slot & 31)`, the shift taking the slot's low
/// five bits, 0x006AF660) is not in the item's `EquippableSlots` (a missing column reads as 0, 0x006AF664: no slot
/// takes the item), or what is in that slot of the live (active) set is irremovable, or the item is two-handed and the
/// off hand's is; `EQUIP_UNUSABLE` (2) where the creature cannot use the item (`CanUseItem`, 0x006AE8B0, always asked,
/// 0x006AF6D3), or a heavy one-hander is for the off hand of a member of the party pool without the ability 3036
/// (0xBDC) among its talents (`HasAbility(3036, 1)`, 0x006AF733, [`has_heavy_off_hand_talent`]); else `EQUIP_OK` (1).
/// No item (`CanEquipItemInSlot`'s callers hold one: the equipment's add, `FindLocationFor`, the template's list) goes
/// in no slot.
///
/// Not ported, there being nothing to port: the party is always there to ask (`GetParty` 0x006A2CC0 is null only with
/// no game or party at all, 0x006AF6FC); `HasAbility` is called outside the pool too and its answer dropped
/// (0x006AF738), a read with no effect; and the reason the exe writes through a pointer (0x006AF75C) is the value
/// returned here, its bool being `== EQUIP_OK`.
pub(crate) fn can_equip_item_in_slot(game: &mut Game<'_>, creature: u32, item: u32, slot: i32) -> u8 {
    if slot == SLOT_INVALID {
        return EQUIP_NO;
    }
    let Some(base) = game.world.item(item).map(|i| i.base_item) else {
        return EQUIP_NO;
    };
    {
        let mask = bitm_base::equippable_slots(game.tables(), base);
        // `SHL EDX, CL` (0x006AF660) takes the low five bits of the count, as `wrapping_shl` does.
        if (mask as u32) & 1u32.wrapping_shl(slot as u32) == 0 {
            return EQUIP_NO;
        }
    }
    let irremovable = |slot: i32| {
        game.world
            .holdings(creature)
            .and_then(|o| o.equipped.get(&slot))
            .and_then(|&i| game.world.item(i))
            .is_some_and(|i| i.irremovable)
    };
    if irremovable(slot) || (two_handed(game.world, game.tables(), item) && irremovable(SLOT_OFFHAND)) {
        return EQUIP_NO;
    }
    if !can_use::can_use_item(game, creature, item) {
        return EQUIP_UNUSABLE;
    }
    if heavy_one_handed(game.world, game.tables(), item)
        && slot == SLOT_OFFHAND
        && membership::in_pool(game.world, creature)
        && !has_heavy_off_hand_talent(game.world, creature)
    {
        return EQUIP_UNUSABLE;
    }
    EQUIP_OK
}

/// `CCCreatureStats::HasAbility(3036, 1)` as `CanEquipItemInSlot` asks it (0x006AF733): the type given (1, pushed at
/// 0x006AF72A) is taken as it is (`GetAbilityType` 0x00719990 reads abi_base only for a type of 0), so only the
/// talents' list is searched (0x007199D0).
fn has_heavy_off_hand_talent(world: &World, creature: u32) -> bool {
    world.abilities(creature).is_some_and(|o| {
        o.of_type(crate::game::abilities::held::AbilityType::Talent)
            .contains(&HEAVY_OFF_HAND_ABILITY)
    })
}

/// `Equipment::FindLocationFor` (0x00797EC0): the slot an item chooses for itself, the first of the equipment's
/// `EQUIPMENT_SLOTS` (20, added by the constructor 0x00798C60) that is empty or holds a removable item (the byte at
/// item +0x630) and that `CanEquipItemInSlot` (0x006AF630, use test and all, 0x00797EC0's call) takes; an irremovable
/// item in the main hand that is two-handed also shuts the off hand, so the search goes on at slot 2. None where no
/// slot fits (the exe's slot 255 and set -1). The slot comes with the equipment's active set.
pub(crate) fn find_location_for(game: &mut Game<'_>, creature: u32, item: u32) -> Option<(i32, i32)> {
    // The equipment's slots are those of its active set (`SlotItemLocation::ItemIn` 0x007F4EA0 asks no set), and the
    // record's set is that attribute (+0x10, read at 0x00797F2B).
    let set = active_set(game.world, creature);
    let mut slot = 0;
    while slot < EQUIPMENT_SLOTS {
        match in_slot(game.world, creature, slot, set) {
            Some(held) if game.world.item(held).is_some_and(|i| i.irremovable) => {
                if slot == SLOT_MAIN && two_handed(game.world, game.tables(), held) {
                    slot = SLOT_RANGEDAMMO;
                    continue;
                }
            }
            _ => {
                // `CanEquipItemInSlot` (0x006AF630) with its use test, as the exe's call at 0x00797F1A (flag 0).
                if can_equip_item_in_slot(game, creature, item, slot) == EQUIP_OK {
                    return Some((slot, set));
                }
            }
        }
        slot += 1;
    }
    None
}

/// The slot and weapon set an equipped item is in.
pub(super) fn equipped_slot_and_set(world: &World, owner: u32, item: u32) -> Option<(i32, i32)> {
    let o = world.holdings(owner)?;
    if let Some((&slot, _)) = o.equipped.iter().find(|&(_, &i)| i == item) {
        return Some((slot, active_set(world, owner)));
    }
    o.weapon_sets
        .iter()
        .find(|&(_, &i)| i == item)
        .map(|(&(set, slot), _)| (slot, set))
}

/// The weapon set an equipped item is in.
pub(in crate::game::items) fn set_of(world: &World, creature: u32, item: u32) -> Option<i32> {
    equipped_slot_and_set(world, creature, item).map(|(_, set)| set)
}

/// `GetItemInEquipSlot`: for the main hand a natural weapon (BITE) first; the engine's made ammunition (item
/// +0x5D0) is none (DAOLib dev/script_commands/inventory.md).
pub(crate) fn item_in_equip_slot(world: &World, creature: u32, slot: i32, set: i32) -> u32 {
    let bite = (slot == SLOT_MAIN)
        .then(|| {
            world
                .holdings(creature)
                .and_then(|o| o.equipped.get(&SLOT_BITE).copied())
        })
        .flatten();
    bite.or_else(|| in_slot(world, creature, slot, set))
        .filter(|i| world.get(*i).is_some() && !is_made(world, *i))
        .unwrap_or(OBJECT_INVALID)
}
