//! Taking, consuming and destroying held items, including partial stacks.

use super::detach;
use crate::game::Game;
use crate::game::items::stacking::{self, Removal};
use crate::game::items::{equipment, owner_told};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::destroy;

/// `CCItem::ForScript_DestroyObject` (0x00752C90), an item's slot 0x198 asked with `delay` milliseconds, its destroy
/// due that long from now (a negative delay as none): with no delay (the `JNZ` at 0x00752C9D) the item first leaves its
/// holder (`ForScript_RemoveItem(item, -1)`, CALL 0x00752CA7: UNEQUIP, INVENTORY_REMOVED; the move it answers is
/// dropped by `~ItemMove` 0x007616C0, which frees its own vector and string and destroys nothing), whether or not a
/// destroy is already pending; then the base slot (`CCObject::ForScript_DestroyObject` 0x00696A60, CALL 0x00752CBB)
/// queues the event 0xB unless one is pending ([`crate::world::destroy::queue`]). The item is destroyed only when that
/// event is delivered, and only if destroyable ([`crate::world::destroy::deliver`]).
///
/// It is how the exe lets go of every item it uses up, so the item is an object still while the events its leaving
/// raised wait in the same queue ahead of event 0xB (an INVENTORY_REMOVED handler reads its tag, its base item and its
/// stack), and for the rest of the script that asked: the script's RemoveItem (0x0066C400), an item merged whole onto
/// a stack by an add (`ItemLocation::Add` 0x00762354, 0x007624B0), made ammunition (`DestroyMadeAmmo` 0x006A5CD0), the
/// items `ForScript_LoadItemsFromTemplate` (0x006C1E30) replaces, a recipe's ingredients (`Inventory::CraftRecipe`
/// 0x0073FE00), the part of an endless stock a buyer had no room for (`Store::BuyItem` 0x007ECF00) and the items a
/// move put out (`ItemMove::DestroyDisplacedItems` 0x007621E0). The exe deletes an item at once only in the
/// inventory screen's destroy (`DropItemMessage` 0x006A72E0, [`crate::game::items::destroy_item`]) and in
/// `Inventory::Add`'s money and recipe branches (0x00740950).
pub(crate) fn for_script_destroy_object(game: &mut Game<'_>, item: u32, delay: i32) {
    if delay == 0 {
        take_item(game, item); // ForScript_RemoveItem(item, -1), CALL 0x00752CA7
    }
    destroy::queue(game.world, item, delay.max(0)); // CALL 0x00696A60 at 0x00752CBB
}

/// Takes `n` of an item from its holder and asks what was taken its destroy (`RemoveItem`, 0x0066C400
/// and the take 0x00762100: DAOLib dev/script_commands/inventory.md): 0 < n < its stack splits
/// that many off as a copy (`split_off`, 0x00759740), which is taken (its holder's owner told: INVENTORY_REMOVED of the
/// copy, as for a whole item, the common "taking" of inventory.md); any other n (-1, 0, -2, its stack or
/// more) takes the whole item, which leaves its holder (INVENTORY_REMOVED queued). What a move done took is then asked
/// its slot 0x198 with 0 (`move.item->ForScript_DestroyObject(0)`, [`for_script_destroy_object`]): its destroy is
/// queued behind the removal's event, so the item is there when that event is delivered. An infinite item
/// (+0x650) counts as a stack of 0x7FFFFFFF there (`ItemLocation::Remove` 0x00761A88), so any n above 0 is a copy of n
/// and the item stays as it is. Nothing for an
/// item that is made ammunition (item +0x5D0, skipped by the handler before the take: `JNZ` at 0x0066C496). Answers how
/// many were removed.
pub(crate) fn remove_item(game: &mut Game<'_>, item: u32, n: i32) -> i32 {
    if equipment::is_made(game.world, item) {
        return 0;
    }
    let Some((taken, count)) = take_count(game, item, n) else {
        return 0;
    };
    if let Some(taken) = taken {
        for_script_destroy_object(game, taken, 0);
    }
    count
}

/// `ItemLocation::Remove` (0x007619E0) as [`remove_item`] asks it, without the destroy: 0 < n < the item's stack
/// (0x7FFFFFFF for an infinite one, 0x00761A88) splits `n` off as a copy (0x00761AAE) and takes the copy, any other n
/// the whole item ([`take_item`]). Answers the item taken (none where the split made
/// nothing) and the count removed; None for no item. `Remove` takes made ammunition as any item: RemoveItem's handler
/// leaves it before the take ([`remove_item`]).
pub(crate) fn take_count(game: &mut Game<'_>, item: u32, n: i32) -> Option<(Option<u32>, i32)> {
    let (stack, infinite, owner) = game.world.item(item).map(|i| (i.stack, i.props.infinite, i.owner))?;
    // `ItemLocation::RemoveItemFromItsLocation` (0x00762100): an unowned item has no location, so it is returned whole
    // without splitting (0x00762127..0x00762140).
    if owner == OBJECT_INVALID {
        return Some((Some(item), stack));
    }
    if let Removal::Part(n) = Removal::of(stack, infinite, n) {
        // The record's place is the stack's, found before the split (`FindItemLocationOrInvalid`, CALL 0x00761A42).
        let set = equipment::set_of(game.world, owner, item);
        let copy = stacking::split_off(game, item, n);
        if let Some(copy) = copy {
            // The location's remove callback with the copy and the record's split byte (+0x30, 0x00761AB6; CALL EDX
            // at 0x00761AE4): the equipment's runs no on-unequip, the stack staying worn, only its ammunition step.
            equipment::equipment_on_item_removed(game, owner, copy, None, set);
            // Remove notifies the original location's possessor (0x00761AE6..0x00761B04).
            // A split arrow never passes through the party backpack.
            owner_told::tell_owner_removed(game, owner, copy);
        }
        return Some((copy, n));
    }
    take_item(game, item);
    Some((Some(item), stack))
}

/// Apply `ItemLocation::RemoveByTag` (0x00761B30) to matching items in removal order. Return the
/// detached IDs and the remaining count. A count of -1 removes whole items, and other nonpositive
/// counts remove nothing.
pub(crate) fn remove_by_tag(game: &mut Game<'_>, items: &[u32], mut remaining: i32) -> (Vec<u32>, i32) {
    let all = remaining == -1;
    let mut moved = Vec::new();
    for &item in items {
        if !all && remaining <= 0 {
            break;
        }
        let Some((Some(out), n)) = take_count(game, item, remaining) else {
            continue;
        };
        moved.push(out);
        if !all {
            remaining -= n;
        }
    }
    (moved, remaining)
}

/// `ScriptBackend::ForScript_RemoveItemsByTag` (0x007621E0): the items of a move (its list at +0x24..+0x28, already out
/// of their holders), each asked its slot 0x198 with 0 (PUSH 0x0 at 0x00762220, CALL EAX at 0x00762222:
/// [`for_script_destroy_object`]: out of any holder, its destroy event 0xB queued now), in the move's order; then the
/// list is cleared (`ECDynArray::Clear` 0x00634F20 at 0x0076222D), which the move's being consumed is here.
///
/// Left: its other caller, `ItemLocation::LoadItemList` (0x007626C0, CALL 0x00762919), hands it the items a loaded
/// item's add pushed out of its place (`ItemLocation::Add` 0x00762240 pushes only the item it found there). The loader
/// empties the location first (`DestroyAllItems` 0x00761720 at 0x0076272D) and a save writes each item at a place of
/// its own, so that move is empty (the test at 0x0076290E) and the call is not reached; the load
/// ([`crate::game::items::saved::restore_item`]) calls nothing here. The read of `s_default` (0x00762211) is for an
/// index past the list, which the loop's own test at 0x007621F8 has ruled out.
pub(crate) fn for_script_remove_items_by_tag(game: &mut Game<'_>, moved: Vec<u32>) {
    for item in moved {
        for_script_destroy_object(game, item, 0); // CALL EAX at 0x00762222
    }
}

/// One item taken off whoever holds it (`ForScript_RemoveItem` 0x00762100 and the holder's `Remove` 0x007619E0): out of
/// its slot or backpack, UNEQUIP where it was worn, then the owner told
/// ([`tell_owner_removed`](crate::game::items::owner_told::tell_owner_removed)). The item is left with no holder, for
/// the caller to place or destroy. Answers the holder; nothing is done for an item held by no one.
pub(crate) fn take_item(game: &mut Game<'_>, item: u32) -> u32 {
    if game.world.item(item).is_none_or(|i| i.owner == OBJECT_INVALID) {
        return OBJECT_INVALID;
    }
    let (from, slot, set) = detach(game, item);
    equipment::equipment_on_item_removed(game, from, item, slot, set);
    owner_told::tell_owner_removed(game, from, item);
    from
}

/// The item's engine event 0x10 (`CCItem::EventHandler` 0x00753B10): one of its stack used up, or, where the stack is
/// below 2, the item's slot 0x198 with 0 (PUSH 0x0 at 0x00753B68, CALL EDX at 0x00753B6C,
/// [`for_script_destroy_object`]): out of its holder at once, destroyed when its event 0xB is delivered. Setting the
/// stack (the item's slot 0x1CC, 0x00752BA0) is the store alone: the hook the exe calls after it (CCItem slot 25,
/// 0x005BDCF0, the same empty function a thread's exit uses) does nothing. Nothing in the exe posts the event; a save's
/// is the only one ([`crate::world::World::next_due_event`]).
pub(crate) fn consume_one(game: &mut Game<'_>, item: u32) {
    let Some(stack) = game.world.item(item).map(|i| i.stack) else {
        return;
    };
    if stack < 2 {
        for_script_destroy_object(game, item, 0); // CALL EDX at 0x00753B6C
    } else if let Some(i) = game.world.item_mut(item) {
        i.stack = stack - 1;
    }
}
