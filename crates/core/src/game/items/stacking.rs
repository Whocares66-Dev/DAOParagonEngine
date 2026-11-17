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
            world: self.world,
            data: self.data,
        }
    }

    /// `arriving` offered to `stack` (`CCItem::MergeStack` 0x00755D10): refused where they do not stack; an infinite stack
    /// takes it whole as it is; a stack the sum fits takes it whole; any other is filled to its StackSize and the rest left
    /// on the arriving item.
    pub(crate) fn merge_stack(&mut self, stack: u32, arriving: u32) -> Merge {
        if !self.records().can_stack(arriving, stack) {
            return Merge::Refused;
        }
        let (Some(there), Some(coming)) = (self.item(stack), self.item(arriving)) else {
            return Merge::Refused;
        };
        if there.props.infinite {
            return Merge::Whole;
        }
        let most = self.max_stack(stack);
        let sum = there.stack + coming.stack;
        if let Some(s) = self.item_mut(stack) {
            s.stack = sum.min(most);
        }
        if sum <= most {
            return Merge::Whole;
        }
        if let Some(a) = self.item_mut(arriving) {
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
        if self.world.inventory_flags & NO_MERGE != 0 {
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
        let data = self.item(item)?;
        let (infinite, stack, holder) = (data.props.infinite, data.stack, data.owner);
        if Removal::of(stack, infinite, n) == Removal::Whole {
            return None;
        }
        let id = self.copy_from(item)?; // 0x007597AE, 0x00759825
        if let Some(c) = self.item_mut(id) {
            c.stack = n;
        }
        if !infinite && let Some(i) = self.item_mut(item) {
            i.stack -= n;
        }
        if self.world.get(holder).is_some() {
            self.put_in(holder, id);
        }
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::items::ItemTemplate;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// Two property ids and a power.
    const PRICED: i32 = 4;
    const OTHER: i32 = 9;
    const POWER: i32 = 3;
    /// A base item that stacks, and its StackSize.
    const STACKING: i32 = 2;
    const STACK_SIZE: i32 = 99;

    /// bitm_base where `STACKING` alone stacks.
    struct Stacks;

    impl Data for Stacks {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == BITM_BASE && column.eq_ignore_ascii_case("StackSize")).then_some(if row == STACKING {
                STACK_SIZE
            } else {
                1
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// Two items alike from one template, both tagged "gem": (world, the asking item, the other).
    fn pair() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let [a, b] = [0; 2].map(|_| {
            let i = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
            w.get_mut(i).unwrap().item = Some(ItemData::of(&ItemTemplate::default()));
            i
        });
        (w, a, b)
    }

    fn data(w: &mut World, i: u32) -> &mut ItemData {
        w.get_mut(i).unwrap().item.as_mut().unwrap()
    }

    fn set_props(w: &mut World, i: u32, properties: &[i32], powers: &[i32]) {
        let props = &mut data(w, i).props;
        props.properties = properties.to_vec();
        props.powers = powers.to_vec();
    }

    fn alike(w: &World, asking: u32, other: u32) -> bool {
        ItemRecords { world: w, data: None }.can_merge_with(asking, other)
    }

    /// What tells two items apart (`CanMergeWith` 0x00755A70, its compares at 0x00755A89 the tag, case and all; 0x00755AAE
    /// the material; 0x00755ACE the ability; 0x00755AEA the store mark; 0x00755B06 damaged; 0x00755B22 indestructible;
    /// 0x00755B3E irremovable; 0x00755B99 the lists' lengths; 0x00755C1F an id not found; 0x00755C66 a power), each a named
    /// change to the second of two alike items.
    #[test]
    fn two_items_stack_only_when_nothing_tells_them_apart() {
        let cases: [(&str, fn(&mut World, u32, u32)); 10] = [
            ("the tag's case", |w, _, b| w.get_mut(b).unwrap().tag = "Gem".into()),
            ("another tag", |w, _, b| w.get_mut(b).unwrap().tag = "ring".into()),
            ("the material", |w, _, b| data(w, b).material += 1),
            ("the ability", |w, _, b| data(w, b).ability += 1),
            ("the store mark", |w, _, b| {
                data(w, b).store_mark = crate::game::store::StoreMark::Bought
            }),
            ("damaged", |w, _, b| data(w, b).damaged = true),
            ("indestructible", |w, _, b| data(w, b).indestructible = true),
            ("irremovable", |w, _, b| data(w, b).irremovable = true),
            ("a longer property list", |w, a, b| {
                set_props(w, a, &[PRICED], &[POWER]);
                set_props(w, b, &[PRICED, OTHER], &[POWER, POWER]);
            }),
            ("a property at another power", |w, a, b| {
                set_props(w, a, &[PRICED, OTHER], &[POWER, POWER]);
                set_props(w, b, &[OTHER, PRICED], &[POWER, POWER + 1]);
            }),
        ];
        let (w, a, b) = pair();
        assert!(alike(&w, a, b) && alike(&w, b, a), "two items alike");
        for (case, change) in cases {
            let (mut w, a, b) = pair();
            change(&mut w, a, b);
            assert!(!alike(&w, a, b), "{case}");
        }
    }

    /// The property lists are walked over the asking item's ids, each looked up at its first place in the other's
    /// (0x00755C15): the same ids in another order are alike; an id repeated on one side makes the answer the asker's; a power
    /// past the end of its list reads as 0 (`s_default` 0x00C1D204).
    #[test]
    fn two_items_property_lists_are_compared_from_the_asking_side() {
        let cases: [(&str, (&[i32], &[i32]), (&[i32], &[i32]), bool, bool); 6] = [
            (
                "the same ids in another order",
                (&[PRICED, OTHER], &[POWER, POWER + 1]),
                (&[OTHER, PRICED], &[POWER + 1, POWER]),
                true,
                true,
            ),
            (
                "an id the other lacks, asked from the side that has it",
                (&[PRICED, OTHER], &[POWER, POWER]),
                (&[OTHER, OTHER], &[POWER, POWER]),
                false,
                true,
            ),
            (
                "the other's first match decides",
                (&[PRICED, OTHER], &[POWER, POWER]),
                (&[PRICED, PRICED], &[POWER + 1, POWER]),
                false,
                false,
            ),
            (
                "an id repeated on the asking side",
                (&[PRICED, PRICED], &[POWER, POWER]),
                (&[PRICED, OTHER], &[POWER, POWER]),
                true,
                false,
            ),
            (
                "a missing power matching a stored 0",
                (&[PRICED], &[]),
                (&[PRICED], &[DEFAULT_POWER]),
                true,
                true,
            ),
            (
                "a missing power against a real one",
                (&[PRICED], &[]),
                (&[PRICED], &[POWER]),
                false,
                false,
            ),
        ];
        for (case, (ids_a, powers_a), (ids_b, powers_b), a_asks, b_asks) in cases {
            let (mut w, a, b) = pair();
            set_props(&mut w, a, ids_a, powers_a);
            set_props(&mut w, b, ids_b, powers_b);
            assert_eq!((alike(&w, a, b), alike(&w, b, a)), (a_asks, b_asks), "{case}");
        }
    }

    /// `CanStack` (0x00755CB0) is the arriving item asking (`MOV ECX, EBX`, `PUSH ESI` at 0x00755CE8): where the lists make the
    /// likeness one-sided, the arriving side decides.
    #[test]
    fn whether_an_item_goes_onto_a_stack_is_the_arriving_items_question() {
        let (mut w, a, b) = pair();
        for i in [a, b] {
            let d = data(&mut w, i);
            d.base_item = STACKING;
            d.stack = 1;
        }
        set_props(&mut w, a, &[PRICED, PRICED], &[POWER, POWER]);
        set_props(&mut w, b, &[PRICED, OTHER], &[POWER, POWER]);
        let r = ItemRecords {
            world: &w,
            data: Some(&Stacks),
        };
        assert!(r.can_stack(a, b));
        assert!(!r.can_stack(b, a));
    }

    /// A removal of `n` from a stack (`ItemLocation::Remove` 0x007619E0): only a count strictly inside the stack splits; an
    /// infinite stack (0x00761A88) splits any count above 0.
    #[test]
    fn a_removal_takes_a_part_only_from_inside_the_stack() {
        let cases = [
            ("all of it", 5, false, -1, Removal::Whole),
            ("none asked", 5, false, 0, Removal::Whole),
            ("the whole stack", 5, false, 5, Removal::Whole),
            ("more than the stack", 5, false, 9, Removal::Whole),
            ("a part", 5, false, 2, Removal::Part(2)),
            ("more than an infinite stack holds", 5, true, 9, Removal::Part(9)),
            ("all of an infinite stack", 5, true, -1, Removal::Whole),
        ];
        for (case, stack, infinite, n, want) in cases {
            assert_eq!(Removal::of(stack, infinite, n), want, "{case}");
        }
    }
}
