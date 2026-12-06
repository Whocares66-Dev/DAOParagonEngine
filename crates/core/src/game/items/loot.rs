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

use crate::game::Game;
use crate::game::combat::body_bag;
use crate::game::combat::decay;
use crate::game::effects::shimmer;
use crate::game::items::equipment;
use crate::game::items::inventory;
use crate::game::items::{DELIVER_NOW, NO_ALERT, REMOVED_EVENT_FLAG};
use crate::world::World;
use crate::world::doors;
use crate::world::game::Data;
use crate::world::objects::placeable;
use crate::world::state::object::ObjectType;

/// A backpack's most entries by default, stacks counting one each: the base constructor `ListItemLocation`
/// (0x007CAAE0) sets the attribute at +0x28 to 0x60. That attribute is what `can_add` tests
/// (`World::max_slots`: the party's for a pool member, which `SetMaxInventorySize` changes); a placeable's
/// starts the same: its item location is an `ItemRepository` (0x0080D310) whose constructor runs `ListItemLocation`'s
/// (0x0080D33E), and `InitFields` 0x0074EA90 makes it.
pub const BACKPACK_MAX: usize = 96;

/// bitm_base row 17, "Money - Copper": an item of StackSize 1,000,000, which the party's `Inventory` turns into its
/// money, not a backpack item (`Inventory::Add` 0x00740950; `Inventory::Remove` 0x00740300 the reverse, lowering the money).
/// Any other holder keeps it as an item in its backpack.
pub(crate) const COPPER: i32 = 17;
/// The flags a creature's takes run under (`CCCreature::HandleMessage` 0x006A1FD0, 0x006A7184): at once, no alert, and
/// INVENTORY_REMOVED's flag 0 set.
const CREATURE_TAKE: u32 = DELIVER_NOW | NO_ALERT | REMOVED_EVENT_FLAG;
/// The body bag's money: the template `gen_im_copper.uti`.
const COPPER_ITEM: &str = "gen_im_copper";

/// A placeable's state: it cannot be added to (the exe's +0x618, which `OpenInventory` sets to
/// !bCanAddItems), what makes its emptying end its use (0x0074E710).
#[cfg(test)]
pub(crate) const CANNOT_ADD: &str = "placeable.container.cannot_add_items";
/// A placeable's state: destroyed when emptied (the exe's +0x614: its template's DieWhenEmpty, `CCPlaceable::ReadFields`
/// 0x00750370 at 0x00750813, `placeable::saved::read_fields`).
#[cfg(test)]
pub(crate) const DESTROY_WHEN_EMPTY: &str = "placeable.container.die_when_empty";
/// The model of a coin bag, whose emptying destroys it (string 0x00B1BD68). A body bag's model is its corpse model
/// (`GetBodyBagModelName` 0x0074CB80), read from the appearance the decay step kept on it.
const COIN_BAG_MODEL: &str = "plc_bagcoin03_0";

/// What a take did: the items it moved (the item as it was, one that merged into a stack too), and whether
/// any failed, for which the creature's takes tell the GUI `Inventory.FlashFullOverlay` (the host's).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loot {
    pub moved: Vec<u32>,
    pub failed: bool,
    /// The `sound_gui` row the interface plays (`PlayGUISound(row, "Click")`), where the take plays one.
    pub sound_row: Option<i32>,
}

/// The `sound_gui` row `CCCreature::HandleMessage_AcquireItemMessage` plays, "Click" (`PlayGUISound(0x12, "Click")` at 0x006A7164).
pub const ACQUIRE_ITEM_CLICK: i32 = 0x12;

/// `SelectedChar.AcquireAllItems <container>` (`CCCreature::HandleMessage` 0x006A1FD0 to
/// `ForScript_MoveAllItems` 0x00763570): every item of the container, in its list order (no droppable,
/// stolen or plot test), moved one by one into the receiver's backpack with the events delivered at once.
/// An item that does not fit stays and the rest are still tried. Nothing for a container or receiver that
/// holds no items.
pub fn acquire_all_items(game: &mut Game<'_>, receiver: u32, container: u32) -> Loot {
    let mut loot = Loot::default();
    if !inventory::possessor(game.world, container) || !inventory::possessor(game.world, receiver) {
        // ForScript_MoveAllItems returns a default ItemMove (byte +0 = 0) for a null possessor, so the JNZ at 0x006A205B
        // is not taken and the overlay flashes.
        loot.failed = true;
        return loot;
    }
    // The list is copied first (0x00762E90), the moves made after: the container's item location as its iterator walks it
    // (a creature's Inventory without its copper).
    let items = inventory::location_items(game.world, container);
    // Under the flags 0x424 (CCCreature::HandleMessage 0x006A1FD0, DAOLib dev/ITEMS.md "Taking loot"): 0x4 no "Items
    // received" alert.
    inventory::with_flags(game, CREATURE_TAKE, |game| {
        for item in items {
            if inventory::move_into(game, item, receiver) {
                loot.moved.push(item);
            } else {
                loot.failed = true;
            }
        }
    });
    loot
}

/// Items made in an object's inventory from a template (the scripts' CreateItemOnObject): for a host that tests a panel.
pub fn create_items_in(game: &mut Game<'_>, owner: u32, resref: &str, count: i32) -> u32 {
    inventory::create_items(game, resref, owner, count, "", true)
}

/// `SelectedChar.AcquireItem <item>` (`CCCreature::HandleMessage` 0x006A70E0): one item, from whatever holds
/// it, into the receiver's backpack. The flags 0x424 are or'd in at 0x006A7184 (restored at 0x006A729B), so the
/// events are delivered at once. The exe's rollback of what a failed move had moved (0x00762FB0) has nothing to undo for one item.
///
/// The "Click" (row [`ACQUIRE_ITEM_CLICK`], 0x006A7164) plays whenever the item exists, before the move; no item, no sound.
pub fn acquire_item(game: &mut Game<'_>, receiver: u32, item: u32) -> Loot {
    let sound_row = inventory::item(game.world, item)
        .is_some()
        .then_some(ACQUIRE_ITEM_CLICK);
    let mut loot = inventory::with_flags(game, CREATURE_TAKE, |game| take_one(game, receiver, item));
    loot.sound_row = sound_row;
    loot
}

/// `Container.AcquireItem <item>` (`CCPlaceable::HandleMessage` 0x0074FCC0): one item, a pack item dropped on
/// the panel, into the placeable's own inventory. The same move, but under the flags 0x400 ONLY (or'd in at
/// 0x0074FD1B, restored at 0x0074FD7E; ITEMS.md "Taking loot"): the events are delivered at once, and neither the
/// 0x20 (REMOVED's flag 0, which no script reads) nor the 0x4 (no new-item notice) bit is set. The creature's single
/// take (`acquire_item`) runs under 0x424.
pub fn container_acquire_item(game: &mut Game<'_>, container: u32, item: u32) -> Loot {
    inventory::with_flags(game, DELIVER_NOW, |game| take_one(game, container, item))
}

/// `Container.InventoryClosedMessage` (`CCPlaceable::HandleMessage` 0x0074E8D0, DAOLib dev/PLACEABLES.md): the
/// panel closed runs the emptied-container check (0x0074E710) on the container, so a body bag opened empty (or
/// emptied by single takes) is not interactive once it is closed, as one emptied by Take All is at once.
pub fn close_container(game: &mut Game<'_>, container: u32) {
    emptied(game, container);
}

fn take_one(game: &mut Game<'_>, to: u32, item: u32) -> Loot {
    let mut loot = Loot::default();
    if !inventory::possessor(game.world, to) || inventory::item(game.world, item).is_none() {
        return loot;
    }
    if inventory::move_into(game, item, to) {
        loot.moved.push(item);
    } else {
        loot.failed = true;
    }
    loot
}

/// The use of a body bag, before anything else on any use (`0x006B9620`, called from sub-action 21 at
/// 0x007A7A0C): a bag whose creature is still there gets that creature's droppable items, its backpack first
/// (its plot items after the rest) then what it wears, and its money, moved in.
/// Neither plot nor stealable flags are tested. Each item moves
/// as `MoveItem` moves it (0x00762C40), under the flags the caller has set, here none, so the events are
/// queued. Then the money (0x006B9620; COMBAT.md "The body bag", read 2026-10-22): when the creature's count
/// (+0xBF0 -> +0x28 -> +0x90) is above 0 new `gen_im_copper` items of that count are made (0x007595A0: the template's own,
/// split into full stacks), each moved into the bag as the others are (0x007634B0 over `MoveItemList` 0x00762D60, so a bag
/// that cannot add one does not get it), and the count lowered by the same amount whether or not they went in
/// (`Money::Subtract`, 0x007CA020); with no item made (JZ 0x006B9879) nothing is moved and the count stays. The order is
/// the backpack, the equipment, the money. The creature's equipped items flagged +0x5D0 (made ammunition, DefaultAmmo)
/// are destroyed first, for each weapon set (0x006A5CD0, `destroy_made_ammo`). Nothing for anything else.
pub fn fill_body_bag(game: &mut Game<'_>, bag: u32) {
    let Some(creature) = game.world.placeable(bag).and_then(|h| h.container.lootable_object) else {
        return;
    };
    if game.world.get(creature).is_none_or(|c| c.kind != ObjectType::Creature) {
        return;
    }
    // Each weapon set below `Equipment::GetSetCount` (0x007977B0), 0x006B9665..0x006B9680.
    for set in 0..super::SETS {
        equipment::destroy_made_ammo(game, creature, set);
    }
    let Some(c) = game.world.holdings(creature) else { return };
    let droppable = |game: &Game<'_>, i: &u32| inventory::item(game.world, *i).is_some_and(|i| i.droppable);
    // A pool member's backpack and purse are the party's (the exe reads the creature's +0xBF0 location here). The
    // Inventory's iterator (`ItemIteratorHandle` 0x007641D0, CALL 0x006B9696; `Inventory::CreateIterator` 0x00740530) is a
    // copy of the Backpack's items then the PlotItems' (0x00740566, 0x00740582), so the moves do not disturb it. A copper item
    // a creature outside the party holds is a Backpack item (`Inventory::Add` 0x00740950 sends copper to the Money only for
    // the party), so it is walked and moved as any other.
    let carried = inventory::backpack_then_plot(game.world, game.world.backpack(creature).to_vec());
    let worn: Vec<u32> = c.equipped.values().chain(c.weapon_sets.values()).copied().collect();
    for item in carried.into_iter().chain(worn) {
        if droppable(game, &item) {
            inventory::move_into(game, item, bag);
        }
    }
    let money = game.world.money(creature);
    if money > 0 {
        // `CreateItemsFromTemplate` (CALL 0x006B986F) with the empty tag: the items are the template's own, their droppable
        // flag included. `ForScript_MoveItemList` (CALL 0x006B988B; `MoveItemList` 0x00762D60) moves each as any item is moved.
        let coppers = inventory::items_from_template(game, COPPER_ITEM, money);
        if !coppers.is_empty() {
            for copper in coppers {
                inventory::move_into(game, copper, bag);
            }
            game.world.purse_add(creature, -money);
        }
    }
}

/// `CCCreature::HasLootableBodyBag` (0x006AB100; DAOLib dev/ITEMS.md, "0x006AB100"): a dead creature's body bag, when it
/// has one worth a click. The exe asks: the creature dead (its vtable +0x1D0); its bag (+0x790) a placeable
/// (`GetPlaceableById` 0x005D5B40); the bag's vtable +0x100(0) non-zero, `CCPlaceable::GetAction` 0x0074C720: the primary
/// action its current state offers ([`placeable_action`](crate::world::objects::placeable::placeable_action)), not its interactive flag (a bag made not interactive that still holds
/// items is lootable, and a state with no action never is); and something to take: the creature's money above 0 or an item of
/// its equipment or backpack for which the predicate 0x006A4440 holds (`CCItem::IsDroppableByte`: item +0x4B0, what the
/// bag's fill moves, `fill_body_bag`), or the bag's own inventory not empty. A host with no state tables (`data` none) has
/// no action to offer. The click's use of it is
/// `GameModeExplore::GetPrimaryActionKind` (0x0070CAD0): kind 8 (use) for such a corpse, and
/// `GameModeExplore::PerformActionOnTarget` (0x00712830) swaps the corpse for its bag before `Orders::UseObject`
/// (DAOLib dev/GUI.md, "What the click does by target").
pub fn lootable_body_bag(world: &World, tables: &dyn Data, creature: u32) -> Option<u32> {
    let c = world.get(creature).filter(|c| c.kind == ObjectType::Creature)?;
    if !world.creature_dead(creature) {
        return None;
    }
    let bag = body_bag::body_bag(world, creature);
    world.get(bag).filter(|b| b.kind == ObjectType::Placeable)?;
    if placeable::placeable_action(world, Some(tables), bag, 0) == 0 {
        return None;
    }
    (body_bag::has_loot(world, c) || !world.holdings(bag)?.inventory.is_empty()).then_some(bag)
}

/// `CCCreature::HandleEmptiedBodyBag` (0x006A93F0), on the creature of an emptied body bag: its innate type-2 effects
/// removed (`RemoveInnateType2Effects` 0x0069B830), made not interactive (`SetObjectInteractive(0)` 0x0069BA70), for a
/// coin bag its link to the bag (+0x790) set to -1, then, where it may decay (`CanCorpseDecay` 0x006A3AD0),
/// `SetDecayDelay(0)` (0x0069F360).
fn handle_emptied_body_bag(game: &mut Game<'_>, creature: u32, coin_bag: bool) {
    shimmer::remove_markers(game, creature);
    shimmer::set_object_interactive(game, creature, false); // CCObject::SetObjectInteractive(0) 0x0069BA70
    if coin_bag && let Some(c) = game.world.creature_mut(creature) {
        c.corpse.body_bag = None;
    }
    if decay::decayable(game.world, game.tables(), creature) {
        decay::set_decay_delay(game.world, creature, 0.0);
    }
}

/// The check after a removal from a placeable, which `Container.InventoryClosedMessage` runs too
/// (0x0074E710): with the container not to be added to (+0x618) and its inventory empty, it is made not
/// interactive; a body bag's creature is handled (`handle_emptied_body_bag`, 0x006A93F0, CALL 0x0074E7C9); a coin
/// bag (by its model's name) and a placeable with +0x614 have their destroy queued ([`crate::world::destroy::queue`]), so
/// the container is still there for the rest of the check and is destroyed when the event falls due. An ordinary body bag
/// stays.
pub(crate) fn emptied(game: &mut Game<'_>, container: u32) {
    if game
        .world
        .get(container)
        .is_none_or(|o| o.kind != ObjectType::Placeable)
    {
        return;
    }
    if game.world.holdings(container).is_some_and(|h| !h.inventory.is_empty()) {
        return;
    }
    // After the +0x618 block, whatever +0x618 is, an empty inventory has its innate type-2 effects removed (0x0074E81E:
    // `RemoveInnateType2Effects`, 0x0074E81C the count test).
    if game
        .world
        .placeable(container)
        .is_none_or(|h| !h.container.cannot_add_items)
    {
        shimmer::remove_markers(game, container);
        return;
    }
    // The model's name is asked only inside the +0x664 != -1 branch (0x0074E77C), with the creature by that id
    // (`GetBodyBagModelName` 0x0074CB80, CALL 0x0074E7A5, which caches its appearance): a placeable with no linked creature is never a coin
    // bag here.
    let creature = game
        .world
        .placeable(container)
        .and_then(|h| h.container.lootable_object.map(|o| o as i32))
        .map(|c| c as u32);
    let coin_bag = creature.is_some_and(|c| {
        let model = doors::get_body_bag_model_name(game.world, Some(game.tables()), container, Some(c));
        model.eq_ignore_ascii_case(COIN_BAG_MODEL)
    });
    let Some(_) = game.world.get(container) else {
        return;
    };
    let destroy = coin_bag
        || game
            .world
            .placeable(container)
            .is_some_and(|h| h.container.die_when_empty);
    shimmer::set_object_interactive(game, container, false); // CCObject::SetObjectInteractive(0) 0x0069BA70
    if let Some(creature) = creature.filter(|&c| game.world.get(c).is_some()) {
        handle_emptied_body_bag(game, creature, coin_bag);
    }
    // `ForScript_DestroyObject(0)` (0x00696A60), for the coin bag and then for +0x614: the destroy's flag set and event 0xB
    // queued, behind the INVENTORY_REMOVED its removal queued; the second call finds the flag set.
    if destroy {
        crate::world::destroy::queue(game.world, container, 0);
    }
    shimmer::remove_markers(game, container); // 0x0074E81E
}
