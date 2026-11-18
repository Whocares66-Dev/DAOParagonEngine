//! Stacks: when two items are one kind of thing, how an arriving item is merged onto a stack, and how a part of a stack is
//! taken off as an item of its own.
//!
//! An item that stacks (arrows, poultices, gems) is one object holding a count. Two stacks join only when nothing a player
//! or a script could tell apart differs between them: the same tag, material, ability, store mark, damaged state,
//! indestructible and irremovable flags, and the same properties at the same powers. A stack never grows past its base
//! item's StackSize; an infinite stack (a store's endless stock) takes everything and stays as it was.
//!
//! What happens, in order:
//! - an item arriving where stacks are ([`Functions::merge_onto`], the merge of `ItemLocation::Add` 0x00762240) is offered
//!   to each stack of the list in turn ([`Functions::merge_stack`], `CCItem::MergeStack` 0x00755D10): a stack with room for
//!   all of it takes it whole and the arriving object is used up; a stack with room for part is filled and the walk goes
//!   on with the rest; what is left over is the caller's to place;
//! - a removal of a count from a stack ([`Removal::of`], the size rule of `ItemLocation::Remove` 0x007619E0) takes the whole
//!   item, or splits the count off as a new item ([`Functions::split_off`], 0x00759740), which keeps the stack's
//!   properties and store mark but none of its script variables or runes.
//!
//! Whether two items are alike is [`ItemRecords::can_merge_with`] (`CCItem::CanMergeWith` 0x00755A70); whether one may go
//! onto the other is [`ItemRecords::can_stack`] (`CCItem::CanStack` 0x00755CB0).

use super::{BITM_BASE, ItemData, ItemProps, NO_MERGE};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;

/// The item records and the base-item table (bitm_base) the stacking rules read.
#[derive(Clone, Copy)]
pub(crate) struct ItemRecords<'a> {
    pub(crate) world: &'a World,
    pub(crate) data: Option<&'a dyn Data>,
}

impl ItemRecords<'_> {
    pub(super) fn item(&self, id: u32) -> Option<&ItemData> {
        self.world.get(id)?.item.as_ref()
    }

    /// bitm_base's StackSize of an item's base item; 0 where it has none.
    pub(crate) fn max_stack(&self, item: u32) -> i32 {
        let base = self.item(item).map(|i| i.base_item);
        base.and_then(|base| self.data?.m2da_int(BITM_BASE, "StackSize", base, ""))
            .unwrap_or(0)
    }

    /// Whether an item stacks (`IsStackable` 0x00753C60): not the engine's made ammunition, and its StackSize above 1.
    pub(crate) fn stacks(&self, item: u32) -> bool {
        self.item(item).is_some_and(|i| !i.made) && self.max_stack(item) > 1
    }

    /// Whether `arriving` may go onto `stack` (`CCItem::CanStack` 0x00755CB0, `this` the arriving item): both stack, the stack
    /// is below its StackSize (so a full stack is passed over and a full arriving item still merges onto one with room), and
    /// the arriving item finds the stack alike. Nothing here tests that the two are one object: the walks do.
    pub(crate) fn can_stack(&self, arriving: u32, stack: u32) -> bool {
        self.stacks(stack)
            && self.stacks(arriving)
            && self.item(stack).is_some_and(|s| s.stack < self.max_stack(stack))
            && self.can_merge_with(arriving, stack)
    }

    /// Whether `item` finds `other` alike (`CCItem::CanMergeWith` 0x00755A70): the tag compared exactly, the material, the
    /// ability, the store mark, damaged, indestructible, irremovable, and the property lists alike ([`same_properties`]).
    pub(crate) fn can_merge_with(&self, item: u32, other: u32) -> bool {
        let (Some(a), Some(ao), Some(b), Some(bo)) = (
            self.item(item),
            self.world.get(item),
            self.item(other),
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
/// `ECDynArray<Attribute<int>>::s_default` at 0x00C1D204 (read at 0x00755C0B, 0x00755C3F and 0x00755C5F), zero in the image.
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
    /// The stack took all of the arriving item, which the caller uses up (MergeStack answers true). An infinite stack takes
    /// everything and keeps its count.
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
    /// A count above 0 and below the stack is a part, any other count (-1, 0, the stack or more) the whole item. An infinite
    /// item counts as a stack of 0x7FFFFFFF (0x00761A70..0x00761A88), so any count above 0 is a part of it.
    pub(crate) fn of(stack: i32, infinite: bool, n: i32) -> Self {
        let have = if infinite { i32::MAX } else { stack };
        if n > 0 && n < have { Self::Part(n) } else { Self::Whole }
    }
}

impl Functions<'_> {
    /// bitm_base's StackSize of an item's base item; 0 where it has none.
    pub(crate) fn max_stack(&self, item: u32) -> i32 {
        self.records().max_stack(item)
    }

    /// Whether an item stacks (`IsStackable` 0x00753C60).
    pub(crate) fn stacks(&self, item: u32) -> bool {
        self.records().stacks(item)
    }

    /// The records the stacking rules read, over this world and its tables.
    pub(crate) fn records(&self) -> ItemRecords<'_> {
        ItemRecords {
            world: self.game.world,
            data: self.game.tables,
        }
    }

    /// `arriving` offered to `stack` (`CCItem::MergeStack` 0x00755D10): refused where they do not stack; an infinite stack
    /// takes it whole as it is; a stack the sum fits takes it whole; any other is filled to its StackSize and the rest left
    /// on the arriving item.
    pub(crate) fn merge_stack(&mut self, stack: u32, arriving: u32) -> Merge {
        if !self.records().can_stack(arriving, stack) {
            return Merge::Refused;
        }
        let (Some(there), Some(coming)) = (
            crate::game::items::inventory::item(self.game.world, stack),
            crate::game::items::inventory::item(self.game.world, arriving),
        ) else {
            return Merge::Refused;
        };
        if there.props.infinite {
            return Merge::Whole;
        }
        let most = self.max_stack(stack);
        let sum = there.stack + coming.stack;
        if let Some(s) = crate::game::items::inventory::item_mut(self.game.world, stack) {
            s.stack = sum.min(most);
        }
        if sum <= most {
            return Merge::Whole;
        }
        if let Some(a) = crate::game::items::inventory::item_mut(self.game.world, arriving) {
            a.stack = sum - most;
        }
        Merge::Part
    }

    /// Whether `item` merged whole onto the stacks of `to`'s list ([`Self::merge_onto`]).
    pub(crate) fn merge_onto_stacks(&mut self, to: u32, item: u32) -> bool {
        self.merge_onto(to, item).is_some()
    }

    /// The merge of `ItemLocation::Add` (0x00762240): unless the global flags hold [`NO_MERGE`] (0x0076231D), `item` is
    /// offered to each entry of the list of `to` it goes to, in order ([`super::inventory::ListItemLocation`]: in an
    /// `Inventory` the list of the item's kind alone, so an item never merges onto a plot item's stack), never to itself
    /// (`Add`'s walk skips the item's own index, 0x00762240's loop). Answers the stack that took the last of it, none where
    /// something is left for the caller to place.
    pub(super) fn merge_onto(&mut self, to: u32, item: u32) -> Option<u32> {
        if self.game.world.inventory_flags & NO_MERGE != 0 {
            return None;
        }
        let entries = super::inventory::ListItemLocation::of(self.records(), to, item).entries();
        entries
            .into_iter()
            .filter(|&stack| stack != item)
            .find(|&stack| self.merge_stack(stack, item) == Merge::Whole)
    }

    /// `n` of an item as an item of its own (0x00759740, the split of `ItemLocation::Remove` 0x00761AAE): a copy of the item
    /// ([`Self::copy_from`]) holding `n`, put where the item is, silently, for the caller to move on. The item's stack falls
    /// by `n`, unless it is infinite (+0x650), which keeps its count and gives any `n`, neither clamped to StackSize nor cut
    /// into stacks. None for a count that is no part of the stack ([`Removal::of`]): the caller takes the whole item.
    pub(crate) fn split_off(&mut self, item: u32, n: i32) -> Option<u32> {
        let data = crate::game::items::inventory::item(self.game.world, item)?;
        let (infinite, stack, holder) = (data.props.infinite, data.stack, data.owner);
        if Removal::of(stack, infinite, n) == Removal::Whole {
            return None;
        }
        let id = self.copy_from(item)?; // 0x007597AE, 0x00759825
        if let Some(c) = crate::game::items::inventory::item_mut(self.game.world, id) {
            c.stack = n;
        }
        if !infinite && let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
            i.stack -= n;
        }
        if self.game.world.get(holder).is_some() {
            self.put_in(holder, id);
        }
        Some(id)
    }
}

#[cfg(test)]
mod tests {}
