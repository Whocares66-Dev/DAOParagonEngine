//! Looting (DAOLib dev/ITEMS.md "Looting" and dev/PLACEABLES.md, read in the exe by lib-agent-2): what the
//! loot panel's buttons send (`SelectedChar.AcquireAllItems <container>`, `SelectedChar.AcquireItem
//! <item>`, `Container.AcquireItem <item>`), the move each makes item by item, and what a body bag's
//! use does first. The panel is the host's; these are the functions it calls.
//!
//! One item's move is the exe's `MoveItem` (0x00762C40 to 0x00762990): the destination's `CanAdd` (a
//! backpack's, 0x007CA890) and the holder's `CanRemove`; then the item leaves its holder (INVENTORY_REMOVED
//! to it) and goes to the destination (INVENTORY_ADDED to it), merged into a stack where one takes it.
//! The takes run under the global flags 0x424, of which 0x400 delivers each event at once (the item is in
//! its new place when its event runs, which the module's item-acquired chain needs: player_core's
//! INVENTORY_ADDED handler sends EVENT_TYPE_CAMPAIGN_ITEM_ACQUIRED to the module by itself, nothing here
//! does). A body bag's fill (0x006B9620) is the same move without them, the events queued.

use crate::interface::GameMode;
use crate::items::{EVENT_INVENTORY_ADDED, EVENT_INVENTORY_REMOVED, EVENT_UNEQUIP};
use crate::vm::events::EventData;
use crate::vm::functions::Functions;
use crate::world::ObjectType;

/// A backpack's most entries by default, stacks counting one each: the base constructor `ListItemLocation`
/// (0x007CAAE0) sets the attribute at +0x28 to 0x60. That attribute is what `can_add` tests
/// (`World::max_slots`: the party's for a pool member, which `SetMaxInventorySize` changes); a placeable's
/// is taken to start the same (inferred: it is the same class).
pub const BACKPACK_MAX: usize = 96;

/// bitm_base row 17, "Money - Copper": an item of StackSize 1,000,000, which an `Inventory` keeps in its
/// money location, not its backpack (0x0073F600, 0x00740300).
const COPPER: i32 = 17;
/// The body bag's money: the template `gen_im_copper.uti`.
const COPPER_ITEM: &str = "gen_im_copper";

/// A placeable's state: it cannot be added to (the exe's +0x618, which `OpenInventory` sets to
/// !bCanAddItems), what makes its emptying end its use (0x0074E710).
pub(crate) const CANNOT_ADD: &str = "cannot_add_items";
/// A placeable's state: destroyed when emptied (the exe's +0x614; who sets it was not found, so none does).
const DESTROY_WHEN_EMPTY: &str = "destroy_when_empty";
/// apr_base, whose CorpseModel names a body bag's model.
const TABLE_APPEARANCE: i32 = 2;
/// The model of a coin bag, whose emptying destroys it (string 0x00B1BD68). The world keeps no placeable's
/// model (`strings["model"]` is for the host to fill); a body bag's is its corpse model, read from the
/// appearance the decay step kept on it.
const COIN_BAG_MODEL: &str = "plc_bagcoin03_0";

/// What a take did: the items it moved (the item as it was, one that merged into a stack too), and whether
/// any failed, for which the exe tells the GUI `Inventory.FlashFullOverlay`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loot {
    pub moved: Vec<u32>,
    pub failed: bool,
}

/// `SelectedChar.AcquireAllItems <container>` (`CCCreature::HandleMessage` 0x006A1FD0 to
/// `ForScript_MoveAllItems` 0x00763570): every item of the container, in its list order (no droppable,
/// stolen or plot test), moved one by one into the receiver's backpack with the events delivered at once.
/// An item that does not fit stays and the rest are still tried. Nothing for a container or receiver that
/// holds no items.
pub fn acquire_all_items(f: &mut Functions<'_>, receiver: u32, container: u32) -> Loot {
    let mut loot = Loot::default();
    if !f.possessor(container) || !f.possessor(receiver) {
        return loot;
    }
    // The list is copied first (0x00762E90), the moves made after.
    let items = f.world.backpack(container).to_vec();
    // Under the flags 0x424 (CCCreature::HandleMessage 0x006A1FD0, DAOLib dev/ITEMS.md "Taking loot"): 0x4 no "Items
    // received" alert.
    let flags = f.world.inventory_flags;
    f.world.inventory_flags |= 0x424;
    for item in items {
        if f.move_into(item, receiver, true) {
            loot.moved.push(item);
        } else {
            loot.failed = true;
        }
    }
    f.world.inventory_flags = flags;
    f.flash_if_failed(&loot);
    loot
}

/// Items made in an object's inventory from a template (the scripts' CreateItemOnObject): for a host that tests a panel.
pub fn create_items_in(f: &mut Functions<'_>, owner: u32, resref: &str, count: i32) -> u32 {
    f.create_items(resref, owner, count, "", true)
}

/// `SelectedChar.AcquireItem <item>` (`CCCreature::HandleMessage` 0x006A70E0): one item, from whatever holds
/// it, into the receiver's backpack. The flags 0x424 are or'd in at 0x006A7184 (restored at 0x006A729B), so the
/// events are delivered at once. The exe's rollback of what a failed move had moved (0x00762FB0) has nothing to undo for one item.
pub fn acquire_item(f: &mut Functions<'_>, receiver: u32, item: u32) -> Loot {
    let flags = f.world.inventory_flags;
    f.world.inventory_flags |= 0x424;
    let loot = take_one(f, receiver, item);
    f.world.inventory_flags = flags;
    loot
}

/// `Container.AcquireItem <item>` (`CCPlaceable::HandleMessage` 0x0074FCC0): one item, a pack item dropped on
/// the panel, into the placeable's own inventory. The same move, but under the flags 0x400 ONLY (or'd in at
/// 0x0074FD1B, restored at 0x0074FD7E; ITEMS.md "Taking loot"): the events are delivered at once, and neither the
/// 0x20 (REMOVED's flag 0, which no script reads) nor the 0x4 (no new-item notice) bit is set. The creature's single
/// take (`acquire_item`) runs under 0x424.
pub fn container_acquire_item(f: &mut Functions<'_>, container: u32, item: u32) -> Loot {
    let flags = f.world.inventory_flags;
    f.world.inventory_flags |= 0x400;
    let loot = take_one(f, container, item);
    f.world.inventory_flags = flags;
    loot
}

/// `Container.InventoryClosedMessage` (`CCPlaceable::HandleMessage` 0x0074E8D0, DAOLib dev/PLACEABLES.md): the
/// panel closed runs the emptied-container check (0x0074E710) on the container, so a body bag opened empty (or
/// emptied by single takes) is not interactive once it is closed, as one emptied by Take All is at once.
pub fn close_container(f: &mut Functions<'_>, container: u32) {
    f.emptied(container);
}

fn take_one(f: &mut Functions<'_>, to: u32, item: u32) -> Loot {
    let mut loot = Loot::default();
    if !f.possessor(to) || f.item(item).is_none() {
        return loot;
    }
    if f.move_into(item, to, true) {
        loot.moved.push(item);
    } else {
        loot.failed = true;
    }
    f.flash_if_failed(&loot);
    loot
}

/// The use of a body bag, before anything else on any use (`0x006B9620`, called from sub-action 21 at
/// 0x007A7A0C): a bag whose creature is still there gets that creature's droppable items, its backpack first
/// then what it wears, and its money, moved in. Neither plot nor stealable flags are tested. Each item moves
/// as `MoveItem` moves it (0x00762C40), under the flags the caller has set, here none, so the events are
/// queued. Then the money (0x006B9620; COMBAT.md "The body bag", read 2026-10-22): when the creature's count
/// (+0xBF0 -> +0x28 -> +0x90) is above 0 a new `gen_im_copper` item of that stack is made (0x007595A0), put into the
/// bag (0x007634B0), and the count lowered by the same amount (`Money::Subtract`, 0x007CA020, lowered). The order is
/// the backpack, the equipment, the money. The creature's equipped items flagged +0x5D0 (being destroyed) are destroyed
/// first (0x006A5CD0), which has no counterpart here. Nothing for anything else.
pub fn fill_body_bag(f: &mut Functions<'_>, bag: u32) {
    let Some(creature) = f
        .world
        .get(bag)
        .and_then(|b| b.state.get("body_bag_of"))
        .map(|&c| c as u32)
    else {
        return;
    };
    if f.world.get(creature).is_none_or(|c| c.kind != ObjectType::Creature) {
        return;
    }
    let Some(c) = f.world.get(creature) else { return };
    let droppable = |f: &Functions<'_>, i: &u32| f.item(*i).is_some_and(|i| i.droppable);
    // A pool member's backpack and purse are the party's (the exe reads the creature's +0xBF0 location here).
    let carried: Vec<u32> = f.world.backpack(creature).to_vec();
    let worn: Vec<u32> = c.equipped.values().chain(c.weapon_sets.values()).copied().collect();
    for item in carried.into_iter().chain(worn) {
        if droppable(f, &item) {
            f.move_into(item, bag, false);
        }
    }
    let purse = f.world.pack_of(creature);
    let money = f
        .world
        .get(purse)
        .and_then(|c| c.state.get("money"))
        .copied()
        .unwrap_or(0);
    if money > 0 {
        f.create_items(COPPER_ITEM, bag, money, "", true);
        if let Some(c) = f.world.get_mut(purse) {
            c.state.insert("money", 0);
        }
    }
}

/// `CCCreature::HasLootableBodyBag` (0x006AB100; DAOLib dev/ITEMS.md, "0x006AB100"): a dead creature's body bag, when it
/// has one worth a click. The exe asks: the creature dead (its vtable +0x1D0); its bag (+0x790) a placeable
/// (`GetPlaceableById` 0x005D5B40); the bag's vtable +0x100(0) non-zero (not read: taken here as the bag being
/// interactive, inferred, #169); and something to take: the creature's money above 0 or an item of its equipment or
/// backpack for which the predicate 0x006A4440 holds (not read: taken here as the item being droppable, what the bag's
/// fill moves, `fill_body_bag`; inferred, #169), or the bag's own inventory not empty. The click's use of it is
/// `GameModeExplore::GetPrimaryActionKind` (0x0070CAD0): kind 8 (use) for such a corpse, and
/// `GameModeExplore::PerformActionOnTarget` (0x00712830) swaps the corpse for its bag before `Orders::UseObject`
/// (DAOLib dev/GUI.md, "What the click does by target").
pub fn lootable_body_bag(world: &crate::world::World, creature: u32) -> Option<u32> {
    let c = world.get(creature).filter(|c| c.kind == ObjectType::Creature)?;
    if !world.creature_dead(creature) {
        return None;
    }
    let bag = c.state.get("body_bag").map(|&b| b as u32)?;
    let b = world.get(bag).filter(|b| b.kind == ObjectType::Placeable)?;
    if b.state.get("interactive").copied().unwrap_or(0) == 0 {
        return None;
    }
    let droppable = |i: &u32| world.get(*i).and_then(|o| o.item.as_ref()).is_some_and(|i| i.droppable);
    let money = world
        .get(world.pack_of(creature))
        .and_then(|p| p.state.get("money"))
        .copied()
        .unwrap_or(0);
    let things = money > 0
        || world.backpack(creature).iter().any(droppable)
        || c.equipped.values().chain(c.weapon_sets.values()).any(droppable)
        || !world.backpack(bag).is_empty();
    things.then_some(bag)
}

/// 0x00755A70's property-list test: lists of the same size, each id of one found in the other with the same power.
fn same_properties(a: &crate::items::ItemProps, b: &crate::items::ItemProps) -> bool {
    let power = |p: &crate::items::ItemProps, i: usize| p.powers.get(i).copied();
    a.properties.len() == b.properties.len()
        && a.properties.iter().enumerate().all(|(i, id)| {
            b.properties
                .iter()
                .position(|o| o == id)
                .is_some_and(|j| power(a, i) == power(b, j))
        })
}

impl Functions<'_> {
    fn flash_if_failed(&mut self, loot: &Loot) {
        if loot.failed {
            // The GUI call (string 0xB0F4C8 to the "inventory" movie); the movie is the host's.
            self.log.push("gui: inventory Inventory.FlashFullOverlay".to_owned());
        }
    }

    /// Whether an item takes a place in the backpack: not a plot item (the `Inventory` keeps those apart,
    /// +0x18) nor copper (the money location, +0x28).
    pub(crate) fn in_backpack(&self, item: u32) -> bool {
        self.item(item).is_some_and(|i| !i.plot && i.base_item != COPPER)
    }

    /// The entries of an object's backpack that count against the limit.
    pub(crate) fn entries(&self, owner: u32) -> usize {
        self.world
            .backpack(owner)
            .iter()
            .filter(|&&i| self.in_backpack(i))
            .count()
    }

    /// The stack in `to`'s backpack an item merges onto (`FindLocationFor`, 0x00761340, through
    /// `Backpack`'s 0x007CA5E0): the first for which `CanStack` (0x00755CB0, `this` the stack there) says yes: both
    /// stack (0x00753C60), the arriving item's size is below its base item's maximum (0x00753070, table 6's column
    /// 0x39974122: that it is `StackSize` is [I]), and 0x00755A70 finds them alike: the tag (+0xB8, an ordinal,
    /// case-sensitive wstring compare), MaterialType (+0x4FC), the ability (+0x660), the trade state (+0x5C0), +0x5E0
    /// (damaged), +0x640 (indestructible), +0x630 (irremovable) and the property lists (+0x680, +0x69C: the same size,
    /// each id in the other with the same power). The template resref and the base item are not compared (the tag stands
    /// for them).
    pub(crate) fn stack_for(&self, to: u32, item: u32) -> Option<u32> {
        self.world
            .backpack(to)
            .iter()
            .copied()
            .find(|&e| self.can_stack(e, item))
    }

    /// `CCItem::CanStack` (0x00755CB0): whether the stack `onto` takes `item` ([`Self::stack_for`] says on what).
    fn can_stack(&self, onto: u32, item: u32) -> bool {
        if onto == item || !self.stacks(item) || !self.stacks(onto) {
            return false;
        }
        let (Some(a), Some(ao), Some(b), Some(bo)) = (
            self.item(item),
            self.world.get(item),
            self.item(onto),
            self.world.get(onto),
        ) else {
            return false;
        };
        let trade = |o: &crate::world::Object| o.state.get(crate::store::TRADE).copied().unwrap_or(0);
        bo.tag == ao.tag
            && b.material == a.material
            && b.ability == a.ability
            && trade(bo) == trade(ao)
            && b.damaged == a.damaged
            && b.indestructible == a.indestructible
            && b.irremovable == a.irremovable
            && same_properties(&b.props, &a.props)
            && a.stack < self.max_stack(item)
    }

    /// The merge of `ItemLocation::Add` (0x00762240), each stack of `to`'s backpack in turn through `MergeStack`
    /// (0x00755D10): an infinite stack takes the item whole and stays as it was; one the sum fits takes it whole; any other
    /// is filled to its maximum and the walk goes on with what is left on the item. Answers whether the item is used up;
    /// if not it is placed with what is left.
    pub(crate) fn merge_onto_stacks(&mut self, to: u32, item: u32) -> bool {
        for onto in self.world.backpack(to).to_vec() {
            if !self.can_stack(onto, item) {
                continue;
            }
            let (Some(there), Some(arriving)) = (self.item(onto), self.item(item)) else {
                continue;
            };
            if there.props.infinite {
                return true;
            }
            let most = self.max_stack(onto);
            let sum = there.stack + arriving.stack;
            if let Some(i) = self.item_mut(onto) {
                i.stack = sum.min(most);
            }
            if sum <= most {
                return true;
            }
            if let Some(i) = self.item_mut(item) {
                i.stack = sum - most;
            }
        }
        false
    }

    /// `Backpack::CanAdd` (0x007CA890), under the `Inventory`'s (0x0073F600): a plot item or copper is let
    /// through; a stack that merges fits; else the entries must be under the limit. (Scripted adds, which
    /// set the flag 0x10 and skip all this, do not come here.)
    fn can_add(&self, to: u32, item: u32) -> bool {
        // A store keeps its items in its own container (+0x444, stores.md), not a Backpack: the backpack's 96 slots
        // are not its limit (#157). No store limit is read (a MaxItems of the .utm is not in DAOLib's notes).
        self.world
            .get(to)
            .is_some_and(|o| o.kind == crate::world::ObjectType::Store)
            || !self.in_backpack(item)
            || self.stack_for(to, item).is_some()
            || (self.entries(to) as i32) < self.world.max_slots(to)
    }

    /// INVENTORY_ADDED or INVENTORY_REMOVED to an inventory's owner, as 0x00763100 and 0x00763240 raise
    /// them: nothing for an item being destroyed; object 0 the item, int 0 1 where delivered at once (the
    /// flag 0x400) and 0 where queued. REMOVED also has flag 0 = bit 5 of the global flags, which the
    /// scripts do not read and nothing here keeps. Delivered through the owner's script as the engine's
    /// `DeliverNow` (0x0064AD80) does.
    fn raise_inventory(&mut self, kind: i32, owner: u32, item: u32, now: bool) {
        if !now {
            self.inventory_event(kind, owner, item);
            return;
        }
        for owner in self.world.inventory_recipients(owner) {
            if self.world.get(owner).is_none() || self.world.get(item).is_none_or(|i| i.destroy_at.is_some()) {
                continue;
            }
            let mut e = EventData::new(kind);
            e.creator = owner;
            e.target = owner;
            e.objects = vec![item];
            e.ints = vec![1];
            if let Err(error) = self.run_on_object(owner, e) {
                self.log.push(format!("event {kind} of {owner}: {error}"));
            }
        }
    }

    /// One item moved into `to` (`MoveItem`, 0x00762C40): nothing if the item is already there; refused if
    /// `to` cannot add it (the holder's `CanRemove` lets everything through that is read). Else it leaves
    /// its holder (UNEQUIP where it was worn, INVENTORY_REMOVED to the holder, then the emptied-container
    /// check, 0x0074FC60), and goes to `to`, merged onto a stack where one takes it, INVENTORY_ADDED to `to`
    /// after (0x00762990: remove, then add; the ADDED event at the end of the add, 0x00762558). Copper going to a
    /// pool member is added to the party's purse and the item deleted (`Inventory::Add` 0x00740950, 0x007409FA to
    /// 0x00740AAB: base item 0x11 and the Inventory's owner the party object); going to any other creature it stays
    /// a copper stack in its backpack and its own money is untouched (`add_item`); the item's own event runs and it is
    /// gone. An item merged into a stack is gone the same way, its size in the stack when the event runs.
    /// `now`: the events delivered at once (the takes) or queued (the body bag's fill).
    pub(crate) fn move_into(&mut self, item: u32, to: u32, now: bool) -> bool {
        let Some(holder) = self.item(item).map(|i| i.owner) else {
            return false;
        };
        // Already in the inventory it goes to: the party's, for any pool member.
        if holder == to || holder == self.world.pack_of(to) {
            return true;
        }
        if !self.can_add(to, item) {
            return false;
        }
        let (from, slot) = self.detach(item);
        if let Some(slot) = slot {
            self.equip_event(EVENT_UNEQUIP, from, item, slot);
        }
        self.raise_inventory(EVENT_INVENTORY_REMOVED, from, item, now);
        self.emptied(from);
        self.add_item(item, to, now);
        true
    }

    /// The add of one item with no holder into `to` (`Inventory::Add` 0x00740950 and `Backpack::Add` 0x00762240):
    /// copper into a pool member's Inventory is added whole to the party's purse and the item deleted, with no
    /// INVENTORY_ADDED (the branch 0x00740A01-0x00740A56 makes no call to 0x00763390, ItemPossessor::OnItemAdded, which
    /// raises it; DAOLib dev/ITEMS.md,
    /// "Copper made by it"; the absence of the raise is [I]); an item merging whole onto stacks is gone the same way
    /// with the event raised (what does not fit is placed); a recipe into a creature's Inventory is learnt and deleted (`learn_recipe`); else it is
    /// placed, the event raised. Answers whether an item was placed or merged (true), false when it was consumed as
    /// money or a recipe.
    pub(crate) fn add_item(&mut self, item: u32, to: u32, now: bool) -> bool {
        if self.learn_recipe(item, to) {
            return false;
        }
        let stack = self.item(item).map_or(0, |i| i.stack);
        let copper = self.item(item).is_some_and(|i| i.base_item == COPPER);
        let purse = self
            .world
            .get(to)
            .filter(|o| o.kind == ObjectType::Creature && copper && crate::party::in_pool(self.world, to))
            .and_then(|_| self.purse(to));
        if let Some(purse) = purse {
            if let Some(p) = self.world.get_mut(purse) {
                let v = p.state.get("money").copied().unwrap_or(0).saturating_add(stack);
                p.state.insert("money", v);
            }
            self.world.destroy(item);
            return false;
        }
        let consumed = self.merge_onto_stacks(to, item);
        if !consumed {
            self.put_in(to, item);
        }
        self.raise_inventory(EVENT_INVENTORY_ADDED, to, item, now);
        // Into the party's inventory (a pool member's, which is the party's): `CCParty`'s OnItemAdded (0x006313A0, its
        // possessor's slot 7; DAOLib dev/ITEMS.md) raises the "Items received" alert after INVENTORY_ADDED unless the
        // global flags hold 0x2 or 0x4 (the 0x4 test inside the 0x2 branch, 0x006313E8), and 0x00629620 makes it only
        // outside the loading mode (GM_LOADING 9) and when none is up (0x00628500(3)). That a merge onto a stack goes
        // through the same slot is [I].
        if self.world.inventory_flags & 0x6 == 0
            && self.world.get(to).is_some_and(|o| o.kind == ObjectType::Creature)
            && crate::party::in_pool(self.world, to)
            && self.world.interface.game_mode != GameMode::Loading
        {
            self.world.interface.items_alert = true;
        }
        if consumed {
            self.world.destroy(item);
        }
        true
    }

    /// `Inventory::Add`'s recipe branch (0x00740950, 0x00740A5E to 0x00740A80; DAOLib dev/ITEMS.md): an item not plot
    /// (+0x2C4 clear: a plot one goes to the plot items first) whose base item (the data tree's `BaseItemID`, +0x4EC,
    /// which the item's registration 0x007546F0 sets from +0x464) is 0x6C, a recipe, is not placed:
    /// `Inventory::LearnRecipe` (0x007408B0) appends its recipe id (+0x670, the data tree's `RecipeID`, which the
    /// template's CraftingRecipeID gives) to the Inventory's list at +0x38
    /// unless the list has it (0x00768B80, the find), then the item is deleted (vtable slot 0 with 1) and the add
    /// answers as copper's does (record +0x1C 0, bytes +0 and +0x30 1); the list's notify is its vtable +0x24. The branch has no owner test (unlike copper's):
    /// a pool member's Inventory is the party's (`World::recipes`), a creature outside the pool has its own
    /// (`Object::recipes`). An `Inventory` is made only for a creature (+0xBF0: 0x006A29A0, 0x006B4070) and the party
    /// (`CCParty` 0x0063A3C0), so a placeable or a store keeps a recipe as an item. The branch makes no call to the
    /// possessor's OnItemAdded (0x00763390, which raises INVENTORY_ADDED) nor to the Backpack (whose owner's OnItemAdded gives the "Items received"
    /// alert), so neither follows, and a stack of recipes is one id. Answers whether the item was taken as a recipe.
    fn learn_recipe(&mut self, item: u32, to: u32) -> bool {
        let Some((base, plot, id)) = self.item(item).map(|i| (i.base_item, i.plot, i.props.crafting_recipe)) else {
            return false;
        };
        if base != crate::crafting::BASE_ITEM_RECIPE
            || plot
            || self.world.get(to).is_none_or(|o| o.kind != ObjectType::Creature)
        {
            return false;
        }
        let holder = self.world.pack_of(to);
        let list = if holder == self.world.party() {
            Some(&mut self.world.recipes)
        } else {
            self.world.get_mut(holder).map(|o| &mut o.recipes)
        };
        if let Some(list) = list
            && !list.contains(&id)
        {
            list.push(id);
        }
        self.world.destroy(item);
        true
    }

    /// The check after a removal from a placeable, which `Container.InventoryClosedMessage` runs too
    /// (0x0074E710): with the container not to be added to (+0x618) and its inventory empty, it is made not
    /// interactive; a body bag's creature is handled (`CCCreature::HandleEmptiedBodyBag`, 0x006A93F0: made not
    /// interactive, for a coin bag its link to the bag (+0x790) set to -1, then, where 0x006A3AD0 allows its decay,
    /// `SetDecayDelay(0)`, 0x0069F360: COMBAT.md); a coin
    /// bag (by its model's name) and a placeable with +0x614 are destroyed. An ordinary body bag stays.
    fn emptied(&mut self, container: u32) {
        let Some(o) = self.world.get(container).filter(|o| o.kind == ObjectType::Placeable) else {
            return;
        };
        if o.state.get(CANNOT_ADD).copied().unwrap_or(0) == 0 || !o.inventory.is_empty() {
            return;
        }
        // The bag's model: one a host filled, else a body bag's corpse model (apr_base CorpseModel of the
        // appearance kept on it by the decay step, 0x0074CB80), which is what the engine's SetModel (0x00752600) gave it.
        let model = o.strings.get("model").cloned().or_else(|| {
            let appearance = *o.state.get("corpse_appearance").filter(|&&a| a != 0)?;
            self.data?.m2da_string(TABLE_APPEARANCE, "CorpseModel", appearance, "")
        });
        let coin_bag = model.is_some_and(|m| m.eq_ignore_ascii_case(COIN_BAG_MODEL));
        let destroy = coin_bag || o.state.get(DESTROY_WHEN_EMPTY).copied().unwrap_or(0) != 0;
        let creature = o.state.get("body_bag_of").map(|&c| c as u32);
        if let Some(o) = self.world.get_mut(container) {
            o.state.insert("interactive", 0);
        }
        if let Some(creature) = creature.filter(|&c| self.world.get(c).is_some())
            && let Some(c) = self.world.get_mut(creature)
        {
            c.state.insert("interactive", 0);
            if coin_bag {
                c.state.remove("body_bag");
            }
        }
        if let Some(creature) = creature.filter(|&c| self.world.get(c).is_some())
            && crate::combat::decay::decayable(self, creature)
        {
            crate::combat::decay::set_decay_delay(self.world, creature, 0.0);
        }
        if destroy {
            self.world.destroy(container);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;
    use crate::items::ItemTemplate;
    use crate::vm::events::Scripts;
    use crate::vm::machine::{Op, Script};
    use crate::vm::value::Value;
    use crate::world::World;
    use crate::world::game::Data;

    /// bitm_base: row 2 a sword (does not stack), 27 arrows (99), 17 copper (1,000,000), 50 a vial.
    struct Tables;

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 6 && column.eq_ignore_ascii_case("StackSize")).then_some(match row {
                27 => 99,
                17 => 1_000_000,
                _ => 1,
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            // apr_base row 77's CorpseModel is a coin bag.
            (table == 2 && column == "CorpseModel" && row == 77).then(|| COIN_BAG_MODEL.to_owned())
        }
        fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
            let (base, stack, plot, recipe) = match resref {
                "sword" => (2, 1, false, 0),
                "arrows" => (27, 99, false, 0),
                "gen_im_copper" => (17, 1_000_000, false, 0),
                "vial" => (50, 1, true, 0),
                "recipe_3" => (108, 1, false, 3),
                "recipe_5" => (108, 1, false, 5),
                "recipe_plot" => (108, 1, true, 7),
                _ => return None,
            };
            Some(ItemTemplate {
                base_item: base,
                stack,
                plot,
                tag: resref.into(),
                ability: -1,
                crafting_recipe: recipe,
                ..Default::default()
            })
        }
    }

    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// "rec": prints the event's type, then how many of the tag "sword" its object holds.
    fn recorder() -> Table {
        let int = |i| Op::Const(Value::Int(i));
        let ops = vec![
            int(0),
            Op::Action { command: 108, args: 0 },
            Op::Action { command: 111, args: 1 },
            Op::Action { command: 50, args: 1 },
            Op::Action { command: 2, args: 2 },
            int(0),
            Op::Const(Value::String(Arc::from("sword"))),
            Op::Const(Value::Object(0)),
            Op::Action { command: 380, args: 2 },
            Op::Action { command: 50, args: 1 },
            Op::Action { command: 2, args: 2 },
            Op::Retn,
        ];
        Table(
            [("rec".to_owned(), Arc::new(Script::assemble("rec", ops)))]
                .into_iter()
                .collect(),
        )
    }

    struct Scene {
        world: World,
        scripts: Table,
        hero: u32,
        chest: u32,
    }

    fn scene() -> Scene {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let hero = world.add(ObjectType::Creature, "hero", "hero", area, [0.0; 3]);
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, [0.0; 3]);
        for o in [hero, chest] {
            world.get_mut(o).unwrap().script = "rec".into();
        }
        world.get_mut(chest).unwrap().state.insert(CANNOT_ADD, 1);
        Scene {
            world,
            scripts: recorder(),
            hero,
            chest,
        }
    }

    impl Scene {
        fn with<T>(&mut self, call: impl FnOnce(&mut Functions<'_>) -> T) -> (T, Vec<String>) {
            let mut f = Functions::new(&mut self.world);
            f.data = Some(&Tables);
            f.scripts = Some(&mut self.scripts);
            let answer = call(&mut f);
            (answer, std::mem::take(&mut f.log))
        }

        fn give(&mut self, to: u32, resref: &str, count: i32) -> u32 {
            self.with(|f| f.create_items(resref, to, count, "", true)).0
        }

        fn stack(&self, item: u32) -> i32 {
            self.world.get(item).unwrap().item.as_ref().unwrap().stack
        }
    }

    #[test]
    fn take_all_moves_in_order_and_each_event_finds_the_item_in_its_place() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let (a, b) = (s.give(chest, "sword", 1), s.give(chest, "sword", 1));
        let (loot, log) = s.with(|f| acquire_all_items(f, hero, chest));
        assert_eq!(
            loot,
            Loot {
                moved: vec![a, b],
                failed: false
            }
        );
        assert_eq!(s.world.get(hero).unwrap().inventory, [a, b]);
        assert!(s.world.get(chest).unwrap().inventory.is_empty());
        // Per item REMOVED (7) to the chest, then ADDED (6) to the hero, each at once: the sword already
        // out of the chest, and already in the hero's pack, as the event runs.
        let digits = |l: &String| l.chars().filter(char::is_ascii_digit).collect::<String>();
        let seen: Vec<String> = log.iter().map(digits).collect();
        assert_eq!(seen, ["7", "1", "6", "1", "7", "0", "6", "2"], "{log:?}");
    }

    #[test]
    fn looting_into_a_member_fills_the_party_backpack_against_its_size() {
        let mut s = scene();
        let (hero, chest) = (s.world.hero(), s.chest);
        let follower = s.world.add(ObjectType::Creature, "f", "f", s.world.module(), [0.0; 3]);
        s.world.get_mut(hero).unwrap().script = "rec".into();
        s.world.get_mut(follower).unwrap().state.insert("follower_state", 2);
        // The hero carries 95 swords, the follower one more: the party's 96, whoever holds them.
        for _ in 0..BACKPACK_MAX - 1 {
            s.give(hero, "sword", 1);
        }
        s.give(follower, "sword", 1);
        assert_eq!(s.world.backpack(hero).len(), BACKPACK_MAX);
        assert_eq!(s.world.backpack(follower).len(), BACKPACK_MAX);
        assert!(s.world.get(hero).unwrap().inventory.is_empty() && s.world.get(follower).unwrap().inventory.is_empty());
        let sword = s.give(chest, "sword", 1);
        let (loot, _) = s.with(|f| acquire_all_items(f, follower, chest));
        assert_eq!(
            loot,
            Loot {
                moved: vec![],
                failed: true
            }
        );
        assert_eq!(s.world.get(chest).unwrap().inventory, [sword]);
        // The size is the party's (+0x28): raised, the same take fits, into the one backpack.
        let size = BACKPACK_MAX as i32 + 1;
        s.world
            .get_mut(s.world.party())
            .unwrap()
            .state
            .insert(crate::world::MAX_SLOTS, size);
        let (loot, _) = s.with(|f| acquire_all_items(f, hero, chest));
        assert_eq!(loot.moved, [sword]);
        assert_eq!(s.world.backpack(follower).len(), BACKPACK_MAX + 1);
        assert_eq!(
            s.world.get(sword).unwrap().item.as_ref().unwrap().owner,
            s.world.party()
        );
        // Copper goes to the one purse.
        let copper = s.give(chest, "gen_im_copper", 30);
        s.with(|f| acquire_item(f, follower, copper));
        assert_eq!(s.world.get(s.world.party()).unwrap().state["money"], 30);
    }

    #[test]
    fn a_stack_fills_to_its_maximum_and_the_rest_goes_on() {
        let mut s = scene();
        let hero = s.hero;
        let first = s.give(hero, "arrows", 1);
        let most = s.with(|f| f.max_stack(first)).0;
        s.world.get_mut(first).unwrap().item.as_mut().unwrap().stack = most - 2;
        let second = s.give(hero, "arrows", most - 1);
        let holder = s.world.add(ObjectType::Placeable, "h", "h", s.world.module(), [0.0; 3]);
        let arriving = s.give(holder, "arrows", 5);
        // Two go on the first, one on the second, and two are left to be placed.
        assert!(!s.with(|f| f.merge_onto_stacks(hero, arriving)).0);
        let stack = |s: &Scene, i: u32| s.world.get(i).unwrap().item.as_ref().unwrap().stack;
        assert_eq!(
            (stack(&s, first), stack(&s, second), stack(&s, arriving)),
            (most, most, 2)
        );
        // What fits is used up.
        let holder = s.world.add(ObjectType::Placeable, "h", "h", s.world.module(), [0.0; 3]);
        let fits = s.give(holder, "arrows", 1);
        s.world.get_mut(first).unwrap().item.as_mut().unwrap().stack = most - 1;
        assert!(s.with(|f| f.merge_onto_stacks(hero, fits)).0);
        assert_eq!(stack(&s, first), most);
        // An infinite stack takes all and stays as it was.
        let holder = s.world.add(ObjectType::Placeable, "h", "h", s.world.module(), [0.0; 3]);
        let endless = s.give(holder, "arrows", 3);
        let mut infinite = s.world.get(first).unwrap().item.clone().unwrap();
        infinite.stack = most - 1;
        infinite.props.infinite = true;
        s.world.get_mut(first).unwrap().item = Some(infinite);
        assert!(s.with(|f| f.merge_onto_stacks(hero, endless)).0);
        assert_eq!(stack(&s, first), most - 1);
    }

    #[test]
    fn a_full_pack_skips_what_does_not_fit_and_merges_stacks() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let stack = s.give(hero, "arrows", 10);
        for _ in 0..BACKPACK_MAX - 1 {
            s.give(hero, "sword", 1);
        }
        assert_eq!(s.world.get(hero).unwrap().inventory.len(), BACKPACK_MAX);
        let sword = s.give(chest, "sword", 1);
        let arrows = s.give(chest, "arrows", 5);
        let vial = s.give(chest, "vial", 1);
        let copper = s.give(chest, "gen_im_copper", 250);
        let sword2 = s.give(chest, "sword", 1);
        let (loot, log) = s.with(|f| acquire_all_items(f, hero, chest));
        // The arrows merged, the plot vial and the copper are not counted against the limit, both swords stay. The
        // hero here is no pool member, so its Inventory's owner is not the party and the copper stays a stack.
        assert_eq!(
            loot,
            Loot {
                moved: vec![arrows, vial, copper],
                failed: true
            }
        );
        assert_eq!(s.stack(stack), 15);
        assert!(s.world.get(arrows).is_none());
        assert_eq!(s.world.get(hero).unwrap().inventory.len(), BACKPACK_MAX + 2);
        assert_eq!(s.world.get(chest).unwrap().inventory, [sword, sword2]);
        assert!(log.iter().any(|l| l.contains("FlashFullOverlay")), "{log:?}");
        // Copper taken by a creature outside the party stays a copper stack (`Inventory::Add` 0x00740950).
        assert!(s.world.get(hero).unwrap().state.get("money").is_none_or(|&m| m == 0));
        assert_eq!(s.stack(copper), 250);
    }

    #[test]
    fn copper_taken_by_a_party_member_goes_to_the_purse_and_is_deleted() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        let copper = s.give(chest, "gen_im_copper", 250);
        let (loot, _) = s.with(|f| acquire_all_items(f, hero, chest));
        assert_eq!(loot.moved, [copper]);
        assert_eq!(s.world.get(s.world.pack_of(hero)).unwrap().state["money"], 250);
        assert!(s.world.get(copper).is_none());
    }

    #[test]
    fn created_copper_onto_a_party_member_is_money_with_no_item_and_no_added_event() {
        // CreateItemOnObject adds through `Inventory::Add` 0x00740950 (DAOLib dev/ITEMS.md "Copper made by it", #178).
        let mut s = scene();
        let hero = s.hero;
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        let queued = s.world.queue_len();
        let id = s.give(hero, "gen_im_copper", 250);
        assert_ne!(id, crate::vm::value::OBJECT_INVALID);
        assert_eq!(s.world.get(s.world.pack_of(hero)).unwrap().state["money"], 250);
        assert!(s.world.get(id).is_none());
        assert!(s.world.backpack(hero).is_empty());
        assert_eq!(s.world.queue_len(), queued);
        // More than one stack (StackSize 1,000,000): the whole amount, however split.
        let id = s.give(hero, "gen_im_copper", 1_500_000);
        assert_ne!(id, crate::vm::value::OBJECT_INVALID);
        assert_eq!(s.world.get(s.world.pack_of(hero)).unwrap().state["money"], 1_500_250);
        assert!(s.world.backpack(hero).is_empty());
    }

    #[test]
    fn created_copper_onto_a_creature_outside_the_pool_stays_a_stack_and_raises_added() {
        let mut s = scene();
        let hero = s.hero;
        let queued = s.world.queue_len();
        let id = s.give(hero, "gen_im_copper", 250);
        assert_eq!(s.world.backpack(hero), [id]);
        assert_eq!(s.stack(id), 250);
        assert!(s.world.get(hero).unwrap().state.get("money").is_none_or(|&m| m == 0));
        assert_eq!(s.world.queue_len(), queued + 1);
    }

    #[test]
    fn a_recipe_into_a_party_member_is_learnt_once_and_deleted_with_no_event() {
        // `Inventory::Add` 0x00740950's base-0x6C branch, `Inventory::LearnRecipe` 0x007408B0 (#216).
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        let queued = s.world.queue_len();
        let id = s.give(hero, "recipe_5", 1);
        assert!(s.world.get(id).is_none(), "the item is deleted");
        assert!(s.world.backpack(hero).is_empty());
        assert_eq!(s.world.recipes, [5]);
        assert_eq!(s.world.queue_len(), queued, "no INVENTORY_ADDED");
        assert!(!s.world.interface.items_alert, "no Items received alert");
        // Learnt already: not appended again, and the item still goes.
        let again = s.give(hero, "recipe_5", 1);
        assert!(s.world.get(again).is_none());
        assert_eq!(s.world.recipes, [5]);
        // In the order learnt; taken from a chest the same way.
        let loot = s.give(chest, "recipe_3", 1);
        assert_eq!(
            s.world.get(chest).unwrap().inventory,
            [loot],
            "a placeable keeps it as an item"
        );
        let (taken, _) = s.with(|f| acquire_item(f, hero, loot));
        assert_eq!(taken.moved, [loot]);
        assert!(s.world.get(loot).is_none());
        assert_eq!(s.world.recipes, [5, 3]);
        assert!(s.world.backpack(hero).is_empty());
    }

    #[test]
    fn a_recipe_into_a_creature_outside_the_pool_is_its_own_and_a_plot_recipe_is_an_item() {
        let mut s = scene();
        let hero = s.hero;
        let id = s.give(hero, "recipe_3", 1);
        assert!(s.world.get(id).is_none());
        assert_eq!(s.world.get(hero).unwrap().recipes, [3]);
        assert!(s.world.recipes.is_empty(), "not the party's");
        // A plot recipe (+0x2C4 set) goes to the plot items before the recipe test: an item, the event raised.
        let queued = s.world.queue_len();
        let plot = s.give(hero, "recipe_plot", 1);
        assert_eq!(s.world.backpack(hero), [plot]);
        assert_eq!(s.world.get(hero).unwrap().recipes, [3]);
        assert_eq!(s.world.queue_len(), queued + 1);
    }

    #[test]
    fn stacks_merge_only_when_can_stack_says_so() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let base = s.give(hero, "arrows", 10);
        let alike = s.give(chest, "arrows", 5);
        let other = |s: &mut Scene, change: &dyn Fn(&mut crate::world::Object)| {
            // Each in a holder of its own: made into the chest it would merge onto `alike`.
            let area = s.world.get(chest).unwrap().area;
            let holder = s.world.add(ObjectType::Placeable, "h", "h", area, [0.0; 3]);
            let item = s.give(holder, "arrows", 5);
            change(s.world.get_mut(item).unwrap());
            s.with(|f| f.stack_for(hero, item)).0
        };
        // The same tag, material, ability, trade state, flags and properties: it merges (the resref is not compared).
        assert_eq!(s.with(|f| f.stack_for(hero, alike)).0, Some(base));
        // A different tag (the compare is case-sensitive), material, ability, trade state or property list: it does not.
        assert_eq!(other(&mut s, &|o| o.tag = "ARROWS".into()), None);
        assert_eq!(other(&mut s, &|o| o.item.as_mut().unwrap().material = 3), None);
        assert_eq!(other(&mut s, &|o| o.item.as_mut().unwrap().ability = 7), None);
        assert_eq!(other(&mut s, &|o| _ = o.state.insert(crate::store::TRADE, 1)), None);
        assert_eq!(other(&mut s, &|o| o.item.as_mut().unwrap().damaged = true), None);
        assert_eq!(other(&mut s, &|o| o.item.as_mut().unwrap().indestructible = true), None);
        assert_eq!(
            other(&mut s, &|o| o.item.as_mut().unwrap().props.properties = vec![5]),
            None
        );
        // Another template under the same tag merges: the tag stands for it.
        assert_eq!(other(&mut s, &|o| o.resref = "other_arrows".into()), Some(base));
    }

    #[test]
    fn an_emptied_body_bag_stays_not_interactive_and_a_coin_bag_goes() {
        let mut s = scene();
        let (hero, bag) = (s.hero, s.chest);
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, [0.0; 3]);
        s.world.get_mut(bag).unwrap().state.insert("body_bag_of", corpse as i32);
        s.give(bag, "sword", 1);
        s.with(|f| acquire_all_items(f, hero, bag));
        assert_eq!(s.world.get(bag).unwrap().state["interactive"], 0);
        assert_eq!(s.world.get(corpse).unwrap().state["interactive"], 0);
        // Its decay starts at once where it may decay (0x006A93F0: SetDecayDelay(0)).
        assert!(s.world.get(corpse).unwrap().creature.decay.delay_set);
        let coins = s.world.add(ObjectType::Placeable, "coins", "coins", module, [0.0; 3]);
        let c = s.world.get_mut(coins).unwrap();
        c.state.insert(CANNOT_ADD, 1);
        c.strings.insert("model", COIN_BAG_MODEL.to_owned());
        s.give(coins, "arrows", 3);
        s.with(|f| acquire_all_items(f, hero, coins));
        assert!(s.world.get(coins).is_none());
        // A container that may be added to is not emptied.
        let open = s.world.add(ObjectType::Placeable, "open", "open", module, [0.0; 3]);
        s.give(open, "sword", 1);
        s.with(|f| acquire_all_items(f, hero, open));
        assert!(s.world.get(open).is_some_and(|o| !o.state.contains_key("interactive")));
    }

    #[test]
    fn an_emptied_body_bag_dressed_as_a_coin_bag_is_destroyed() {
        let mut s = scene();
        let hero = s.hero;
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, [0.0; 3]);
        let bag = s.world.add(ObjectType::Placeable, "bag", "bag", module, [0.0; 3]);
        let o = s.world.get_mut(bag).unwrap();
        o.state.insert("body_bag_of", corpse as i32);
        o.state.insert("corpse_appearance", 77);
        o.state.insert(CANNOT_ADD, 1);
        s.give(bag, "arrows", 3);
        s.with(|f| acquire_all_items(f, hero, bag));
        assert!(s.world.get(bag).is_none());
        // Another corpse model leaves the bag.
        let other = s.world.add(ObjectType::Placeable, "bag2", "bag2", module, [0.0; 3]);
        let o = s.world.get_mut(other).unwrap();
        o.state.insert("body_bag_of", corpse as i32);
        o.state.insert("corpse_appearance", 5);
        o.state.insert(CANNOT_ADD, 1);
        s.give(other, "arrows", 3);
        s.with(|f| acquire_all_items(f, hero, other));
        assert!(s.world.get(other).is_some());
    }

    #[test]
    fn closing_an_empty_body_bags_panel_makes_it_not_interactive() {
        let mut s = scene();
        let bag = s.chest;
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, [0.0; 3]);
        let o = s.world.get_mut(bag).unwrap();
        o.state.insert("body_bag_of", corpse as i32);
        o.state.insert(CANNOT_ADD, 1);
        s.with(|f| close_container(f, bag));
        assert_eq!(s.world.get(bag).unwrap().state["interactive"], 0);
        // A bag still holding something stays usable.
        let full = s.world.add(ObjectType::Placeable, "full", "full", module, [0.0; 3]);
        s.world.get_mut(full).unwrap().state.insert(CANNOT_ADD, 1);
        s.give(full, "sword", 1);
        s.with(|f| close_container(f, full));
        assert!(!s.world.get(full).unwrap().state.contains_key("interactive"));
    }

    #[test]
    fn a_single_take_works_both_ways() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let (a, b) = (s.give(chest, "sword", 1), s.give(chest, "sword", 1));
        let (loot, _) = s.with(|f| acquire_item(f, hero, b));
        assert_eq!(
            loot,
            Loot {
                moved: vec![b],
                failed: false
            }
        );
        assert_eq!(s.world.get(hero).unwrap().inventory, [b]);
        assert_eq!(s.world.get(chest).unwrap().inventory, [a]);
        let (loot, _) = s.with(|f| container_acquire_item(f, chest, b));
        assert_eq!(
            loot,
            Loot {
                moved: vec![b],
                failed: false
            }
        );
        assert_eq!(s.world.get(chest).unwrap().inventory, [a, b]);
        assert!(s.world.get(hero).unwrap().inventory.is_empty());
        // Nothing for an item that is not there.
        assert_eq!(s.with(|f| acquire_item(f, hero, 9999)).0, Loot::default());
    }

    #[test]
    fn a_body_bags_use_moves_the_droppable_items_and_the_money_in() {
        let mut s = scene();
        let (corpse, bag) = (s.hero, s.chest);
        s.world.get_mut(bag).unwrap().state.insert("body_bag_of", corpse as i32);
        let (kept, carried, worn) = (
            s.give(corpse, "sword", 1),
            s.give(corpse, "sword", 1),
            s.give(corpse, "sword", 1),
        );
        s.world.get_mut(kept).unwrap().item.as_mut().unwrap().droppable = false;
        s.world.get_mut(corpse).unwrap().state.insert("money", 130);
        s.with(|f| f.detach(worn));
        s.world.get_mut(corpse).unwrap().equipped.insert(4, worn);
        s.world.get_mut(worn).unwrap().item.as_mut().unwrap().owner = corpse;
        s.with(|f| fill_body_bag(f, bag));
        let held = s.world.get(bag).unwrap().inventory.clone();
        assert_eq!(held.len(), 3);
        assert_eq!(held[..2], [carried, worn]);
        let copper = held[2];
        assert_eq!(
            (s.world.get(copper).unwrap().resref.as_str(), s.stack(copper)),
            ("gen_im_copper", 130)
        );
        assert_eq!(s.world.get(corpse).unwrap().inventory, [kept]);
        assert!(s.world.get(corpse).unwrap().equipped.is_empty());
        assert_eq!(s.world.get(corpse).unwrap().state["money"], 0);
        // Not a body bag: nothing.
        s.with(|f| fill_body_bag(f, corpse));
    }

    #[test]
    fn a_corpse_has_a_lootable_body_bag_while_it_or_its_bag_holds_something() {
        // #238: a click on a dead darkspawn opens its bag (0x006AB100, 0x0070CAD0, 0x00712830).
        let mut s = scene();
        let bag = s.chest;
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, [0.0; 3]);
        s.world.get_mut(bag).unwrap().state.insert("body_bag_of", corpse as i32);
        s.world.get_mut(bag).unwrap().state.insert("interactive", 1);
        s.world.get_mut(corpse).unwrap().state.insert("body_bag", bag as i32);
        let vial = s.give(corpse, "sword", 1);
        // Alive: no.
        s.world.set_dead_for_test(corpse, false);
        assert_eq!(lootable_body_bag(&s.world, corpse), None);
        // Dead with a droppable item: its bag.
        s.world.set_dead_for_test(corpse, true);
        assert_eq!(lootable_body_bag(&s.world, corpse), Some(bag));
        // The item moved into the bag: still the bag.
        s.with(|f| fill_body_bag(f, bag));
        assert!(s.world.backpack(bag).contains(&vial));
        assert_eq!(lootable_body_bag(&s.world, corpse), Some(bag));
        // Emptied (taken by the hero): nothing to take, and the bag not interactive.
        let hero = s.hero;
        s.with(|f| acquire_all_items(f, hero, bag));
        assert_eq!(lootable_body_bag(&s.world, corpse), None);
        // A bag not interactive is not offered, whatever it holds.
        s.give(bag, "sword", 1);
        s.world.get_mut(bag).unwrap().state.insert("interactive", 0);
        assert_eq!(lootable_body_bag(&s.world, corpse), None);
        // Not a creature: none.
        assert_eq!(lootable_body_bag(&s.world, bag), None);
    }
}
