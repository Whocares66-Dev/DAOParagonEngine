//! Stacks: when two items are one kind of thing, how an arriving item is merged onto a stack, and how a part of a stack
//! is taken off as an item of its own.
//!
//! An item that stacks (arrows, poultices, gems) is one object holding a count. Two stacks join only when nothing a
//! player or a script could tell apart differs between them: the same tag, material, ability, store mark, damaged
//! state, indestructible and irremovable flags, and the same properties at the same powers. A stack never grows past
//! its base item's StackSize; an infinite stack (a store's endless stock) takes everything and stays as it was.
//!
//! What happens, in order:
//! - an item arriving where stacks are ([`merge_onto`](crate::game::items::stacking::merge_onto), the merge of
//!   `ItemLocation::Add` 0x00762240) is offered to each stack of the list in turn
//!   ([`merge_stack`](crate::game::items::stacking::merge_stack), `CCItem::MergeStack` 0x00755D10): a stack with room
//!   for all of it takes it whole and the arriving object is used up; a stack with room for part is filled and the walk
//!   goes on with the rest; what is left over is the caller's to place;
//! - a removal of a count from a stack ([`Removal::of`], the size rule of `ItemLocation::Remove` 0x007619E0) takes the
//!   whole item, or splits the count off as a new item ([`split_off`](crate::game::items::stacking::split_off),
//!   0x00759740), which keeps the stack's properties and store mark but none of its script variables or runes.
//!
//! Whether two items are alike is [`ItemRecords::can_merge_with`] (`CCItem::CanMergeWith` 0x00755A70); whether one may
//! go onto the other is [`ItemRecords::can_stack`] (`CCItem::CanStack` 0x00755CB0).

use super::{ItemProps, NO_MERGE};
use crate::game::Game;
use crate::game::items::inventory;
use crate::tables::bitm_base;
use crate::world::World;
use crate::world::game::Data;

/// The item records and the base-item table (bitm_base) the stacking rules read.
#[derive(Clone, Copy)]
pub(crate) struct ItemRecords<'a> {
    pub(crate) world: &'a World,
    pub(crate) data: &'a dyn Data,
}

impl super::ItemData {
    pub(crate) fn stackable(&self, tables: &dyn Data) -> bool {
        !self.made && bitm_base::stack_size(tables, self.base_item) > 1
    }
}

impl ItemRecords<'_> {
    /// bitm_base's StackSize of an item's base item; 0 where it has none.
    pub(crate) fn max_stack(&self, item: u32) -> i32 {
        self.world
            .item(item)
            .map_or(0, |i| bitm_base::stack_size(self.data, i.base_item))
    }

    /// Whether an item stacks (`IsStackable` 0x00753C60): not the engine's made ammunition, and its StackSize above 1.
    pub(crate) fn stacks(&self, item: u32) -> bool {
        self.world.item(item).is_some_and(|i| i.stackable(self.data))
    }

    /// Whether `arriving` may go onto `stack` (`CCItem::CanStack` 0x00755CB0, `this` the arriving item): both stack,
    /// the stack is below its StackSize (so a full stack is passed over and a full arriving item still merges onto one
    /// with room), and the arriving item finds the stack alike. Nothing here tests that the two are one object: the
    /// walks do.
    pub(crate) fn can_stack(&self, arriving: u32, stack: u32) -> bool {
        self.stacks(stack)
            && self.stacks(arriving)
            && self.world.item(stack).is_some_and(|s| s.stack < self.max_stack(stack))
            && self.can_merge_with(arriving, stack)
    }

    /// Whether `item` finds `other` alike (`CCItem::CanMergeWith` 0x00755A70): the tag compared exactly, the material,
    /// the ability, the store mark, damaged, indestructible, irremovable, and the property lists alike
    /// ([`same_properties`]).
    pub(crate) fn can_merge_with(&self, item: u32, other: u32) -> bool {
        let (Some(a), Some(ao), Some(b), Some(bo)) = (
            self.world.item(item),
            self.world.get(item),
            self.world.item(other),
            self.world.get(other),
        ) else {
            return false;
        };
        bo.tag == ao.tag
            && b.material == a.material
            && b.ability == a.ability
            && b.store_mark == a.store_mark
            && b.damaged == a.damaged
            && b.indestructible == a.indestructible
            && b.irremovable == a.irremovable
            && same_properties(&a.props, &b.props)
    }
}

/// The power read for an index past the end of an item's power list: the arrays' default element,
/// `ECDynArray<Attribute<int>>::s_default` at 0x00C1D204 (read at 0x00755C0B, 0x00755C3F and 0x00755C5F), zero in the
/// image.
const DEFAULT_POWER: i32 = 0;

/// The property lists alike, as `CanMergeWith` walks them (0x00755BF0 on): of one length, and each of `a`'s ids, at its
/// first place in `b`'s list (`IndexOf`, 0x00755C15), with the same power. The walk is over `a` alone, so with an id
/// repeated on one side the answer depends on which item asks.
fn same_properties(a: &ItemProps, b: &ItemProps) -> bool {
    let power = |p: &ItemProps, i: usize| p.powers.get(i).copied().unwrap_or(DEFAULT_POWER);
    a.properties.len() == b.properties.len()
        && a.properties.iter().enumerate().all(|(i, id)| {
            b.properties
                .iter()
                .position(|o| o == id)
                .is_some_and(|j| power(a, i) == power(b, j))
        })
}

/// How much of an arriving item a stack took (`CCItem::MergeStack` 0x00755D10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Merge {
    /// The two do not stack: nothing changed.
    Refused,
    /// The stack was filled to its StackSize and the rest is still on the arriving item (MergeStack answers false).
    Part,
    /// The stack took all of the arriving item, which the caller uses up (MergeStack answers true). An infinite stack
    /// takes everything and keeps its count.
    Whole,
}

/// What a removal of a count from an item takes (`ItemLocation::Remove` 0x007619E0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Removal {
    /// The whole item leaves its place.
    Whole,
    /// The count is split off as a new item, the stack staying where it is.
    Part(i32),
}

impl Removal {
    /// A count above 0 and below the stack is a part, any other count (-1, 0, the stack or more) the whole item. An
    /// infinite item counts as a stack of 0x7FFFFFFF (0x00761A70..0x00761A88), so any count above 0 is a part of it.
    pub(crate) fn of(stack: i32, infinite: bool, n: i32) -> Self {
        let have = if infinite { i32::MAX } else { stack };
        if n > 0 && n < have { Self::Part(n) } else { Self::Whole }
    }
}

/// [`ItemRecords::max_stack`] over this world and its tables.
pub(crate) fn max_stack(world: &World, tables: &dyn Data, item: u32) -> i32 {
    records(world, tables).max_stack(item)
}

/// [`ItemRecords::stacks`] over this world and its tables.
pub(crate) fn stacks(world: &World, tables: &dyn Data, item: u32) -> bool {
    records(world, tables).stacks(item)
}

/// The records the stacking rules read, over this world and its tables.
pub(crate) fn records<'a>(world: &'a World, tables: &'a dyn Data) -> ItemRecords<'a> {
    ItemRecords { world, data: tables }
}

/// `arriving` offered to `stack` (`CCItem::MergeStack` 0x00755D10): refused where they do not stack; an infinite stack
/// takes it whole as it is; a stack the sum fits takes it whole; any other is filled to its StackSize and the rest left
/// on the arriving item.
pub(crate) fn merge_stack(world: &mut World, tables: &dyn Data, stack: u32, arriving: u32) -> Merge {
    if !records(world, tables).can_stack(arriving, stack) {
        return Merge::Refused;
    }
    let (Some(there), Some(coming)) = (world.item(stack), world.item(arriving)) else {
        return Merge::Refused;
    };
    if there.props.infinite {
        return Merge::Whole;
    }
    let most = max_stack(world, tables, stack);
    let sum = there.stack + coming.stack;
    if let Some(s) = world.item_mut(stack) {
        s.stack = sum.min(most);
    }
    if sum <= most {
        return Merge::Whole;
    }
    if let Some(a) = world.item_mut(arriving) {
        a.stack = sum - most;
    }
    Merge::Part
}

/// Whether `item` merged whole onto the stacks of `to`'s list ([`merge_onto`]).
pub(crate) fn merge_onto_stacks(world: &mut World, tables: &dyn Data, to: u32, item: u32) -> bool {
    merge_onto(world, tables, to, item).is_some()
}

/// The merge of `ItemLocation::Add` (0x00762240): unless the global flags hold [`NO_MERGE`] (0x0076231D), `item` is
/// offered to each entry of the list of `to` it goes to, in order ([`super::inventory::ListItemLocation`]: in an
/// `Inventory` the list of the item's kind alone, so an item never merges onto a plot item's stack), never to itself
/// (`Add`'s walk skips the item's own index, 0x00762240's loop). Answers the stack that took the last of it, none where
/// something is left for the caller to place.
pub(super) fn merge_onto(world: &mut World, tables: &dyn Data, to: u32, item: u32) -> Option<u32> {
    if world.inventory_flags().0 & NO_MERGE != 0 || !records(world, tables).stacks(item) {
        return None;
    }
    // Improvement over the exe. RestoreFollowerInventory and RestorePartyInventory
    // need the original IDs. A merge in the chest, including on reload, would
    // detach a stack from its owner and slot. Taking it out clears that record.
    let stored = !world.party_state().stored_items.is_empty() && inventory::is_placeable(world, to);
    if stored && world.party_state().stored_items.contains_key(&item) {
        return None;
    }
    let apart = world.is_inventory(to);
    let is_party = world.is_party_inventory(to);
    let kind = world.item(item).map(|d| inventory::InventoryList::of(d, is_party));
    let len = world.backpack(to).len();
    for idx in 0..len {
        let Some(&stack) = world.backpack(to).get(idx) else {
            break;
        };
        if stack == item || (stored && world.party_state().stored_items.contains_key(&stack)) {
            continue;
        }
        if apart && world.item(stack).map(|d| inventory::InventoryList::of(d, is_party)) != kind {
            continue;
        }
        if merge_stack(world, tables, stack, item) == Merge::Whole {
            return Some(stack);
        }
    }
    None
}

/// `n` of an item as an item of its own (0x00759740, the split of `ItemLocation::Remove` 0x00761AAE): a copy of the
/// item ([`copy_from`](crate::game::items::inventory::copy_from)) holding `n`, with no holder.
/// The item's stack falls by `n`, unless it is infinite (+0x650), which keeps its count and gives
/// any `n`, neither clamped to StackSize nor cut into stacks. None for a count that is no part of the stack
/// ([`Removal::of`]): the caller takes the whole item.
pub(crate) fn split_off(game: &mut Game<'_>, item: u32, n: i32) -> Option<u32> {
    let data = game.world.item(item)?;
    let (infinite, stack) = (data.props.infinite, data.stack);
    if Removal::of(stack, infinite, n) == Removal::Whole {
        return None;
    }
    let id = inventory::copy_from(game, item)?; // 0x007597AE, 0x00759825
    if let Some(c) = game.world.item_mut(id) {
        c.stack = n;
    }
    if !infinite && let Some(i) = game.world.item_mut(item) {
        i.stack -= n;
    }
    Some(id)
}
