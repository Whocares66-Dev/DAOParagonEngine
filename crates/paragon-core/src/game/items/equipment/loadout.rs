use super::super::{
    EVENT_EQUIP, EVENT_UNEQUIP, NO_AMMO, NO_CAN_ADD, NO_EVENTS, NO_MERGE, NO_NEW_MARK, NO_WRAPPER_CHECK, SETS,
    SLOT_INVALID, SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO, WEAPON_SLOTS, active_set, in_slot, resolve_set,
};
use super::ammunition::{equipment_on_item_added_ammunition, is_made, make_ammo_for_main_hand};
use super::appearance::equip_event;
use super::slots::equipped_slot_and_set;
use super::{
    EQUIP_OK, TYPE_AMMO, TYPE_MELEE, TYPE_SHIELD, TYPE_STAFF, add_stats, can_equip_item_in_slot, destroy_made_ammo,
    find_location_for, remove_stats, slot_item, two_handed,
};
use crate::game::Game;
use crate::game::abilities::passives;
use crate::game::combat::is_creature;
use crate::game::items::{
    inventory, owner_told,
    stacking::{self, Merge},
};
use crate::game::party::membership;
use crate::gui::quickbar;
use crate::gui::tutorials::send_training_event;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::bitm_base;

/// script.ldf's `EVENT_TYPE_TRAINING_UNEQUIP` (0x42E) and `EVENT_TYPE_TRAINING_EQUIP` (0x42F): the training events
/// `CCCreature::Unequip` (0x006B788D) and `CCCreature::Equip` (0x006BCBA4) send with the slot.
const TRAINING_UNEQUIP: i32 = 0x42E;
const TRAINING_EQUIP: i32 = 0x42F;

/// `Equipment::OnItemRemoved` (0x00797E20), the equipment's remove callback, run for an item
/// [`detach`](crate::game::items::inventory::detach) took off a creature: `slot` the slot it left in the active set,
/// `set` the weapon set it left (none for an item not worn). Where it left the active set (the record's set, or the
/// active one for a set not below `GetSetCount`, against the attribute at 0x00797E53), the rest of `OnItemUnequipped`
/// (0x006C19F0, CALL at 0x00797E67; its stats already off, [`remove_stats`]), UNEQUIP and all; then, for a launcher
/// (bitm_base `Ammo`, column 0xE6203B7E, not 0: `CRules::GetInt` at 0x00797E91), the set's made ammunition destroyed
/// (`DestroyMadeAmmo` 0x006A5CD0, CALL at 0x00797EA1), after the UNEQUIP, so its handler still sees the ammunition in
/// RANGEDAMMO.
///
/// The record's byte +0x30, which skips the on-unequip (0x00797E57), is set by `ItemLocation::Remove` (0x00761AB6)
/// alone, for a part split off a stack: the stack stays in its slot and the record's item is the copy.
/// [`take_count`](crate::game::items::inventory::take_count) hands that copy here with no `slot` and the stack's `set`,
/// so the ammunition step alone runs for it (0x00797E6C on).
///
/// Not ported: the equipment with no owning creature (0x00797E29: Paragon's equipment is the creature's own maps); the
/// dirty byte (0x00797EA8: the exe's bookkeeping).
pub(in crate::game::items) fn equipment_on_item_removed(
    game: &mut Game<'_>,
    creature: u32,
    item: u32,
    slot: Option<i32>,
    set: Option<i32>,
) {
    if let Some(slot) = slot {
        equip_event(game, EVENT_UNEQUIP, creature, item, slot); // CALL 0x006C19F0 at 0x00797E67
    }
    if let Some(set) = set
        && let Some(removed) = game.world.item(item)
        && bitm_base::ammo(game.tables, removed.base_item) != 0
    {
        destroy_made_ammo(game, creature, set); // CALL 0x006A5CD0 at 0x00797EA1
    }
}

/// `CCCreature::Equip`: an item into a slot of a weapon set (255 lets the item choose: its
/// first EquippableSlots slot free, else its first; -1 the active set). What the slot held
/// goes to the inventory; in the active set a two-hander unequips the other hand (the on-equip's `CCCreature::Unequip`,
/// 0x006C174E and 0x006C1798); a melee weapon, shield or staff
/// clears the set's ammunition. In the active set the item's stats go on and EQUIP runs at
/// once; in another set it waits there, with no stats and no EQUIP: the Equipment add callback
/// (`0x00797D10`) runs the creature's on-equip for the active set alone, and only stores the
/// item's location otherwise (DAOLib dev/ITEMS.md, "Read for DAOParagonEngine #169 (items)").
/// A set of -1 (or any not below the set count) is the active one (`Equipment::AddAt` `0x00797AA0`, which sends the
/// active set's add to the live slots and any other to that set's storage). Only weapons and ammunition have a
/// stowed slot. Armour and accessories are shared by both sets.
/// False where the creature or the item is not (the callers' lookups), or the slot does not take the item.
///
/// The order is `CCCreature::Equip`'s (0x006BC7F0), under the global flags 0x52 for the whole call (no inventory
/// events, no backpack limit, no new mark):
/// 1. the ammunition step, before anything asks whether the slot takes the item (0x006BC863..0x006BC957): ammunition
///    that is not made destroys the set's made ammunition (`DestroyMadeAmmo` 0x006A5CD0), and a main hand item whose
///    bitm_base `Ammo` (0xE6203B7E) is 0 or another base item is unequipped (`CCCreature::Unequip` 0x006B7690), then
///    the off hand, read before it;
/// 2. the move (0x006BC995): its slot chosen, refused or taken; an item already there is a move done with nothing
///    moved;
/// 3. after a move done (0x006BCA49), a melee weapon, shield or staff (bitm_base `Type` 2, 3, 5) unequips the set's
///    RANGEDAMMO unless it is made (0x006BCAB8..0x006BCB1C), after the new item's EQUIP; then, for a member of the
///    active party, the tutorial control's `SendEvent(0x42F, slot)` (0x006BCB41..0x006BCBA4);
/// 4. moved or not, the stats' `UpdateQuickbarUsable` (0x0071D4A0).
pub fn equip(game: &mut Game<'_>, creature: u32, item: u32, slot: i32, set: i32) -> bool {
    if !is_creature(game.world, creature) {
        return false;
    }
    let Some(base) = game.world.item(item).map(|i| i.base_item) else {
        return false;
    };
    let kind = bitm_base::type_(game.tables, base);
    inventory::with_flags(game, NO_EVENTS | NO_CAN_ADD | NO_NEW_MARK, |game| {
        let set = resolve_set(game.world, creature, set);
        // The ammunition step, at entry (0x006BC87F), ahead of the move's slot test.
        if kind == TYPE_AMMO && !is_made(game.world, item) {
            destroy_made_ammo(game, creature, set);
            if let Some((main, main_item)) = slot_item(game.world, creature, SLOT_MAIN, set) {
                let shoots = bitm_base::ammo(game.tables, main_item.base_item);
                if shoots == 0 || shoots != base {
                    let off = in_slot(game.world, creature, SLOT_OFFHAND, set);
                    unequip(game, creature, main);
                    if let Some(off) = off {
                        unequip(game, creature, off);
                    }
                }
            }
        }
        let moved = equip_move(game, creature, item, slot, set);
        if let Some(slot) = moved {
            if matches!(kind, TYPE_MELEE | TYPE_SHIELD | TYPE_STAFF)
                && let Some(ammo) = in_slot(game.world, creature, SLOT_RANGEDAMMO, set)
                && !is_made(game.world, ammo)
            {
                // After the move and the new item's EQUIP (0x006BCB26).
                unequip(game, creature, ammo);
            }
            if membership::in_party(game.world, creature) {
                send_training_event(game, TRAINING_EQUIP, i32::from(slot as u8));
            }
        }
        quickbar::update_quickbar_usable(game, creature);
        moved.is_some()
    })
}

/// Part of `ItemLocation::MoveItemTo` (0x00762990): the move whose destination is a creature's equipment
/// (`MoveItemToSlot` 0x00762C40 for slot 255), the move of [`equip`] and of the script's RestoreFollowerInventory; an
/// inventory destination is [`inventory::move_into`]'s. The slot the item went to, none where the move was refused. The item leaves its place as any item does ([`inventory::take_item`], `RemoveItemFromItsLocation`
/// 0x00762100 at 0x00762AC5: its location's remove callback, then its possessor's `OnItemRemoved`, so a placeable it
/// was the last item of is dealt with as emptied) and is added to the slot (`TryAddItem` 0x00762010 to
/// `ItemLocation::Add` 0x00762240): merged onto an occupant that stacks with it, else the occupant put out, the
/// equipment's add callback (`Equipment::OnItemAdded` 0x00797D10) and the creature told as the equipment's possessor
/// ([`owner_told::creature_item_added`]). The events are raised as the global flags say: `Equip` holds 0x2, so its
/// move is silent; the restore holds 0x100 alone, so the chest and the follower hear of the item. What the add puts
/// out (the occupant, the rest of an item merged in part) goes into the wearer's backpack, made ammunition asked its
/// destroy, as `Equip` moves the move's displaced list (`MoveItemsTo(backpack)` at 0x006BCA5D, under 0x10).
///
/// Improvement over the exe: `CCParty::ForScript_RestoreFollowerInventory` (0x00639290) drops the `ItemMove` its
/// `MoveItemTo` answers unread, whose destructor (`~ItemMove` 0x007616C0) is empty, so an item the restore puts out of an
/// occupied slot is left in no place, lost; here it goes into the follower's backpack as `Equip`'s does.
pub(crate) fn equip_move(game: &mut Game<'_>, creature: u32, item: u32, slot: i32, set: i32) -> Option<i32> {
    // [`equip`] has found the item.
    let bypass = game.world.inventory_flags().0 & NO_WRAPPER_CHECK != 0;
    let mask = bitm_base::equippable_slots(game.tables, game.world.item(item)?.base_item);
    let active = active_set(game.world, creature);
    let (slot, set) = if slot == SLOT_INVALID {
        // The item chooses its slot (`MoveItem`'s 0x00762C40 through `Equipment::FindLocationFor` 0x00797EC0), whose
        // record carries the equipment's active set (0x00797F2B), not the set asked for.
        find_location_for(game, creature, item)?
    } else {
        if !(0..32).contains(&slot) || (!bypass && mask & (1 << slot) == 0) {
            return None;
        }
        // Improvement over the exe. EquipmentSet (0x0080D390) has only the three weapon slots.
        // In a stowed set GetItemAt (0x007F5170) finds no armour and SetItemAt (0x007F5200)
        // silently discards it after detachment.
        // Earlier Paragon saves recorded the active set even for armour in storage chests.
        let set = if WEAPON_SLOTS.contains(&slot) {
            resolve_set(game.world, creature, set)
        } else {
            active
        };
        (slot, set)
    };
    // Equipment::SameKey (0x007973A0) compares the resolved slot and set before moving (0x00762A62).
    if in_slot(game.world, creature, slot, set) == Some(item) {
        return Some(slot);
    }
    // `Equipment::CanAdd` (0x007970D0) asks `CanEquipItemInSlot` (0x006AF630, with the creature's use test) of the slot
    // before the item moves, unless the global flags hold 0x100 (the wrappers' bypass); `CCCreature::Equip` 0x006BC7F0
    // does not set it, so the inventory screen and EquipItem refuse an item the creature cannot use.
    if !bypass && can_equip_item_in_slot(game, creature, item, slot) != EQUIP_OK {
        return None;
    }
    inventory::take_item(game, item); // RemoveItemFromItsLocation, CALL at 0x00762AC5
    // Displaced occupant or partial-merge remainder; moved to backpack after `OnItemAdded` and `EQUIP` return
    // (`MoveItemsTo(backpack)` at 0x006BCA5D).
    let mut displaced = None;
    // The item the add ends with is either a stack it merged into or the item placed.
    let added = 'add: {
        if let Some(occupant) = in_slot(game.world, creature, slot, set) {
            if let Some(remainder) = merged_into_occupant(game, item, occupant) {
                displaced = remainder;
                break 'add occupant;
            }
            // The occupant taken out whole and put on the move's displaced list (`Remove(occupant, -1)`,
            // 0x007624EB..0x00762539).
            inventory::take_item(game, occupant);
            displaced = Some(occupant);
        }
        let in_active = set == active;
        let o = game.world.holdings_mut(creature)?;
        if in_active {
            o.equipped.insert(slot, item);
        } else {
            o.weapon_sets.insert((set, slot), item);
        }
        if !inventory::place_at_owner(game.world, item, creature) {
            return None;
        }
        if in_active {
            // `CCCreature::OnItemEquipped` (0x006C16E0), which the equipment's add runs for the active set alone
            // (0x00797D10), the item already in its slot: a two-handed item has whatever the active set's off hand holds
            // unequipped (`CCCreature::Unequip` 0x006B7690, CALL at 0x006C174E), whatever slot it went to; then an item put
            // in the off hand has the active set's main hand unequipped where that is two-handed (CALL at 0x006C1798), read
            // after the first. A stowed set's item runs no on-equip, so nothing in that set is unequipped.
            if two_handed(game.world, game.tables, item)
                && let Some(off) = in_slot(game.world, creature, SLOT_OFFHAND, active)
            {
                unequip(game, creature, off); // CALL 0x006C174E
            }
            if slot == SLOT_OFFHAND
                && let Some(main) =
                    in_slot(game.world, creature, SLOT_MAIN, active).filter(|m| two_handed(game.world, game.tables, *m))
            {
                unequip(game, creature, main); // CALL 0x006C1798
            }
            // The item's stats and properties, outside a load (+0xC58 is 0: 0x006C17E4, 0x006C17ED); the rest of the
            // on-equip, from the appearance's slot (0x006C1801) to EQUIP, is `equip_event`'s.
            add_stats(game, creature, item);
            equip_event(game, EVENT_EQUIP, creature, item, slot);
        }
        item
    };
    // The end of `Equipment::OnItemAdded` (0x00797D7E), for the active set and a stowed one alike, then the possessor's
    // slot 7 (0x00762589).
    equipment_on_item_added_ammunition(game, creature, added, set);
    owner_told::creature_item_added(game, creature, added);
    if let Some(occupant) = displaced
        && game.world.item(occupant).is_some_and(|i| i.owner == OBJECT_INVALID)
    {
        if is_made(game.world, occupant) {
            inventory::for_script_destroy_object(game, occupant, 0);
        } else {
            inventory::add_to_location(game, occupant, creature);
        }
    }
    Some(slot)
}

/// The occupant's merge of `ItemLocation::Add` (0x00762240), which an equip is: unless the flags hold 0x1 (0x0076231D),
/// an arriving item that stacks onto what the slot holds (`CanStack` 0x0076232E, `MergeStack` 0x0076233E), arrows
/// equipped onto the same arrows, merges into it, and the move is done. Merged whole, the arriving item is asked its
/// destroy (its slot 0x198 with 0 at 0x00762354); merged in part, the rest goes on the move's list of items put out
/// (0x007623E1), which goes into the wearer's backpack after `OnItemAdded`. Either way the equipment's hook is told of
/// the stack with the record's merged byte set (0x0076235D, 0x007623D9), so it runs no on-equip (0x00797D4A: the stack
/// is worn already) and only its ammunition step. Answers `Some(remainder)` when merged, `None` when refused.
fn merged_into_occupant(game: &mut Game<'_>, item: u32, occupant: u32) -> Option<Option<u32>> {
    if game.world.inventory_flags().0 & NO_MERGE != 0 {
        return None;
    }
    match stacking::merge_stack(game.world, game.tables, occupant, item) {
        Merge::Refused => None,
        Merge::Whole => {
            inventory::for_script_destroy_object(game, item, 0); // 0x00762354
            Some(None)
        }
        Merge::Part => Some(Some(item)),
    }
}

/// `CCCreature::Unequip(item)` (0x006B7690) on `creature`, under the global flags 0x42 for the call (no inventory
/// events, no new mark). The slot and set are the item's location's (0x006B7708): an equipped item's own, anything
/// else 255 and -1, the active set (a backpack's key, `ListItemLocation::FindItemLocation` 0x007CAA00, writes slot 0xFF
/// and set -1 at 0x007CAA3E, 0x007CAA45; no location leaves them so). Then:
/// - made ammunition (+0x5D0, 0x006B773D): the set's made ammunition destroyed (`DestroyMadeAmmo` 0x006A5CD0), the
///   move done;
/// - anything else moves into the creature's backpack (`MoveItemToSlot` 0x00762C40 to `MoveItemTo` 0x00762990), from
///   wherever it is: nothing asks that it is equipped, so an item in another holder, or already in the backpack (taken
///   out and added again, `MoveItemTo` 0x00762990), is a move too; a backpack that refuses it (`CanAddChecked`
///   0x007611A0) leaves it
///   where it was, the move not done.
///
/// After a move done (0x006B7797): ammunition (bitm_base `Type` 7) with a main hand in the set whose `Ammo` is not 0
/// has ammunition made (`MakeAmmunition` 0x006A0750, 0x006B7813); then, for a member of the active party, the tutorial
/// control's `SendEvent(0x42E, slot)` (0x006B782C..0x006B788D). Done or not, the stats' `UpdateQuickbarUsable`
/// (0x0071D4A0). Whether the move was done.
pub fn unequip(game: &mut Game<'_>, creature: u32, item: u32) -> bool {
    if !is_creature(game.world, creature) {
        return false;
    }
    let Some(base) = game.world.item(item).map(|i| i.base_item) else {
        return false;
    };
    inventory::with_flags(game, NO_EVENTS | NO_NEW_MARK, |game| {
        let owner = game.world.item(item).map_or(OBJECT_INVALID, |i| i.owner);
        let (slot, set) = equipped_slot_and_set(game.world, owner, item).unwrap_or((SLOT_INVALID, -1));
        if is_made(game.world, item) {
            // 0x006B773D not taken: the destroy, the move marked done, and on to the quickbar alone.
            destroy_made_ammo(game, creature, resolve_set(game.world, creature, set));
            quickbar::update_quickbar_usable(game, creature);
            return true;
        }
        // Unequip has no way to put back a partial stack after the slot's removal
        // callback. As for a purchase, check that the entire stack fits first.
        let done = inventory::move_whole_into(game, item, creature);
        if done {
            if bitm_base::type_(game.tables, base) == TYPE_AMMO {
                let set = resolve_set(game.world, creature, set);
                make_ammo_for_main_hand(game, creature, set);
            }
            if membership::in_party(game.world, creature) {
                send_training_event(game, TRAINING_UNEQUIP, i32::from(slot as u8));
            }
        }
        quickbar::update_quickbar_usable(game, creature);
        done
    })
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
pub(crate) fn switch_weapon_set(game: &mut Game<'_>, creature: u32, next: i32) {
    // The switch sets the global flags 0x202: no inventory events, and no ammunition made (0x006A0780).
    inventory::with_flags(game, NO_EVENTS | NO_AMMO, |game| switch_sets(game, creature, next));
}

fn switch_sets(game: &mut Game<'_>, creature: u32, next: i32) {
    let now = active_set(game.world, creature);
    // A set not below `GetSetCount` (0x0079780C) or the active one (the compare at 0x0079781B) is no switch.
    if !(0..SETS).contains(&next) || now == next || game.world.get(creature).is_none() {
        return;
    }
    for slot in WEAPON_SLOTS {
        let Some(item) = game.world.holdings_mut(creature).and_then(|o| o.equipped.remove(&slot)) else {
            continue;
        };
        // `RemoveItemFromItsLocation` (0x00762100) detaches the weapon and runs `OnItemUnequipped`
        // before `TryAddItem` stows it into the previous weapon set (0x007978A8..0x0079791D).
        remove_stats(game, creature, item);
        if let Some(i) = game.world.item_mut(item) {
            i.owner = OBJECT_INVALID;
        }
        equip_event(game, EVENT_UNEQUIP, creature, item, slot);
        if game.world.item(item).is_some_and(|i| i.owner == OBJECT_INVALID) {
            if let Some(o) = game.world.holdings_mut(creature) {
                o.weapon_sets.insert((now, slot), item);
            }
            if let Some(i) = game.world.item_mut(item) {
                i.owner = creature;
            }
        }
    }
    for slot in WEAPON_SLOTS {
        let Some(item) = game
            .world
            .holdings(creature)
            .and_then(|o| o.weapon_sets.get(&(next, slot)).copied())
        else {
            continue;
        };
        // `CCCreature::Equip` (CALL 0x007979E4) with the set -1 the storage's iterator gives (0x007F4E70). Where it
        // answers 0 (the creature cannot use the item in the slot) the item goes to the creature's backpack under the
        // flags |= 0x10 (`MoveItemToSlot` 0x00762C40, CALL 0x00797A1F after the flags' OR at 0x007979EB, put back
        // after).
        let equipped = equip(game, creature, item, slot, -1); // CALL 0x007979E4
        if !equipped {
            inventory::with_flags(game, NO_CAN_ADD, |game| inventory::move_into(game, item, creature)); // CALL 0x00797A1F
        }
    }
    if let Some(o) = game.world.creature_mut(creature) {
        o.gear.active_weapon_set = next;
    }
    passives::reapply_passives_for_weapons(game, creature);
}
