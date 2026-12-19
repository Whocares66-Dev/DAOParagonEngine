//! Move items between locations, update holders, and route recipes and money.

use super::{ListItemLocation, NO_ITEM_LIMIT, find_location_for_or_invalid, in_backpack, take_item};
use crate::game::Game;
use crate::game::crafting;
use crate::game::items::loot::COPPER;
use crate::game::items::{
    self, ADD_ITEM_TO, NO_ALERT, NO_CAN_ADD, NO_EVENTS, NO_NEW_MARK, NO_WRAPPER_CHECK, equipment, owner_told, stacking,
};
use crate::game::party::item_abilities;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;

/// Puts an item in an object's inventory (the backpack): the party's for a pool member, which then
/// is the item's owner (the exe's item +0x4A8 names the inventory's owner); the item takes the
/// object's area and place.
pub(crate) fn put_in(game: &mut Game<'_>, to: u32, item: u32) {
    // The party's OnItemAdded (0x006313A0) gives the pool the item's ability.
    if place_in(game.world, to, item, None) && game.world.pack_of(to) == game.world.party() {
        item_abilities::add_item_ability_to_members(game, item);
    }
}

/// [`put_in`]'s placement alone, the pool given no ability: whether the item is new to the inventory.
fn place_in(world: &mut World, to: u32, item: u32, index: Option<usize>) -> bool {
    let holder = world.pack_of(to);
    // An `Inventory` keeps its backpack, its plot items and its money in three locations and lists them in that order
    // (`Inventory` slot 3 0x00740430, inventory.md), so a backpack item arriving goes before the plot items that are
    // in the one list here, and a restore does not leave them first.
    let at = index.or_else(|| {
        if world.is_inventory(holder) && in_backpack(world, holder, item) {
            world
                .holdings(holder)?
                .inventory
                .iter()
                .position(|&i| !in_backpack(world, holder, i))
        } else {
            None
        }
    });
    let Some(o) = world.holdings_mut(holder) else {
        return false;
    };
    let added = !o.inventory.contains(&item);
    if added {
        o.inventory.insert(at.unwrap_or(o.inventory.len()), item);
    }
    let (area, position) = world
        .place(to)
        .map_or((OBJECT_INVALID, Vec3::ZERO), |o| (o.area, o.position));
    if let Some(o) = world.place_mut(item) {
        o.area = area;
        o.position = position;
    }
    if let Some(i) = world.item_mut(item) {
        i.owner = holder;
    }
    added
}

/// Sets `item`'s area, position, and owner to `owner`'s; false when `owner` has no place.
pub(in crate::game::items) fn place_at_owner(world: &mut World, item: u32, owner: u32) -> bool {
    let Some(&crate::world::state::object::place::Place { area, position, .. }) = world.place(owner) else {
        return false;
    };
    if let Some(o) = world.place_mut(item) {
        o.area = area;
        o.position = position;
    }
    if let Some(i) = world.item_mut(item) {
        i.owner = owner;
    }
    true
}

/// Takes an item off whoever holds it: out of its slot (what its stats added taken off) or its inventory. Answers the
/// holder, the slot it was equipped in (of the active set) and the weapon set it was equipped in (any set), for the
/// caller to run the equipment's remove callback
/// ([`equipment_on_item_removed`](crate::game::items::equipment::equipment_on_item_removed)) once the item is where it
/// goes.
pub(crate) fn detach(game: &mut Game<'_>, item: u32) -> (u32, Option<i32>, Option<i32>) {
    let owner = game.world.item(item).map_or(OBJECT_INVALID, |i| i.owner);
    let active = items::active_set(game.world, owner);
    let mut slot = None;
    let mut set = None;
    if let Some(o) = game.world.holdings_mut(owner) {
        slot = o.equipped.iter().find(|(_, i)| **i == item).map(|(s, _)| *s);
        if let Some(s) = slot {
            o.equipped.remove(&s);
            set = Some(active);
        } else {
            set = o.weapon_sets.iter().find(|(_, i)| **i == item).map(|((s, _), _)| *s);
        }
        o.weapon_sets.retain(|_, i| *i != item);
        o.inventory.retain(|i| *i != item);
    }
    if slot.is_some() {
        equipment::remove_stats(game, owner, item);
    }
    if let Some(i) = game.world.item_mut(item) {
        i.owner = OBJECT_INVALID;
    }
    (owner, slot, set)
}

/// `ListItemLocation::ReAddItem` (0x007CA770): an item of a list location taken out whole (`ItemLocation::Remove` with
/// count -1, the holder's vtable slot 0x8 at 0x007CA7CC) and added again (`Backpack::AddItem` 0x00761940, 0x007CA7DF),
/// which finds it a new place, with the global flags or'd with 0x46 = no events, no alert, no new mark ([`NO_EVENTS`],
/// [`NO_ALERT`], [`NO_NEW_MARK`]) and put back after (0x007CA7ED). The add is the Backpack's, which sets the flags' bit
/// 3 around itself (`OR EAX, 0x8` at 0x0076197E, [`ADD_ITEM_TO`]) and goes to the location's `Add` (0x00762240), so an
/// item that stacks merges onto an entry that takes it. Both moves' records (`ItemMove`) are destroyed unread
/// (0x007CA7D2, 0x007CA7E8) and nothing is answered (`RET 0x4`). The holder's slot 0x28, called by
/// [`notify_holder`](crate::game::items::inventory::notify_holder) (0x007566D8, 0x00752C1E, 0x00752C5E, 0x00752DAE).
///
/// Left: `add_item` begins with `Inventory::Add`'s (0x00740950) recipe and copper branches, which `Backpack::AddItem`
/// does not pass through. Neither is reached here: a recipe or copper not plot is never an entry of an Inventory's
/// backpack, because the add that would have put it there consumed it.
pub(crate) fn re_add_item(game: &mut Game<'_>, item: u32, owner: u32) {
    with_flags(game, NO_EVENTS | NO_ALERT | NO_NEW_MARK, |game| {
        take_item(game, item);
        items::add_item_to(game, item, owner); // 0x007CA7DF
    });
}

/// The destination's `CanAdd` (the wrapper 0x007611A0 over `Backpack::CanAdd` 0x007CA890, under the `Inventory`'s
/// 0x0073F600): passed by the global flags 0x100 (the wrapper) and 0x10 (the backpack); else, in an `Inventory`, a
/// plot item or copper needs no slot, and here a recipe neither (the improvement over the exe on
/// `ItemData::takes_backpack_slot`); a stack that merges fits; else the entries must
/// be under the limit, which a store's repository has none of (-1). A placeable's repository exempts nothing.
/// `ListItemLocation::CanAdd` (0x007CA890) counts the list's array (+0xC..+0x10) against its MaxItems (+0x28): full
/// where the count is at or past it and it is not [`NO_ITEM_LIMIT`] (0x007CA8C1-0x007CA8CF), so another negative
/// limit, as a load may give (0x007CA990), refuses everything but a stack.
fn can_add(world: &World, tables: &dyn Data, to: u32, item: u32) -> bool {
    has_room(world, to, item) || find_location_for_or_invalid(world, tables, to, item).is_some()
}

fn has_room(world: &World, to: u32, item: u32) -> bool {
    if world.inventory_flags().0 & (NO_CAN_ADD | NO_WRAPPER_CHECK) != 0 {
        return true;
    }
    let max = world.max_slots(to);
    max == NO_ITEM_LIMIT
        // The raw list includes items that do not count against the limit.
        || (world.backpack(to).len() as i32) < max
        // `Inventory::CanAdd` (0x0073F600) admits a plot item and copper (base item 0x11) before it asks the backpack.
        // A recipe passes here too, which is not that function's: it is the improvement over the exe that
        // `ItemData::takes_backpack_slot` documents.
        || (world.is_inventory(to) && world.item(item).is_some_and(|d| !d.takes_backpack_slot(true)))
        || (world.backpack_entries(to) as i32) < max
}

/// None when everything fits. A full pack may still have space in matching stacks.
fn partial_count(game: &Game<'_>, item: u32, to: u32) -> Option<i32> {
    let world = &*game.world;
    if has_room(world, to, item) || world.backpack(to).contains(&item) {
        return None;
    }
    let count = ListItemLocation::of(stacking::records(world, game.tables), to, item).merge_count(item);
    (count < world.item(item)?.stack).then_some(count)
}

/// A purchase's move ([`move_into`] for `Store::BuyItem` 0x007ECF00), refused before anything moves unless the whole
/// lot fits. Improvement over the exe: `BuyItem` moves with `MoveItemFindingPlace` (0x00762C40), whose merge
/// (`CCItem::MergeStack` 0x00755D10) can fill the buyer's stack before the rest is refused, and charges nothing for a
/// failed move (0x007ED0B8), so the units merged were the buyer's for free.
pub(crate) fn move_whole_into(game: &mut Game<'_>, item: u32, to: u32) -> bool {
    partial_count(game, item, to).is_none() && move_into(game, item, to)
}

/// One item moved into `to` (`MoveItem`, 0x00762C40 over 0x00762990: remove, then add): nothing if the item is
/// already at the place found for it in the list it goes to, which only a repository's item can be
/// ([`move_item_to`]); refused if `to` cannot add it (`can_add`; the holder's `CanRemove` lets everything through that
/// is read). Else it leaves its holder (`take_item`) and goes to `to` (`add_item`), merged onto a stack where one
/// takes it, INVENTORY_ADDED to `to` after (the ADDED event at the end of the add, 0x00762558). The global flags
/// say how: 0x2 no events, 0x400 delivered at once, 0x10 and 0x100 no limit, 0x4 no alert (`inventory_flags`).
///
/// `ItemLocation::MoveItemToSlot` (0x00762C40) itself adds three things to `MoveItemTo`, none of them a rule here:
/// - no item answers the default ItemMove (the jump at 0x00762C95), the first test below;
/// - the place in the destination is the destination's own (`FindLocationForOrInvalid` 0x00761340, CALL 0x00762CBD),
///   which `add_item` asks for;
/// - after the move, the destination owner's item possessor (`GetItemPossessorById` 0x005D5C20) is called at its
///   slot +0x10 with the move (0x00762CFD). That slot is the empty `ret 4` (0x00455850) in the base's table
///   (0x00B1C258) and in the creature's (0x00B10334), the placeable's (0x00B1BF30) and the store's (0x00B24184), so
///   nothing follows a move. The party overrides none of it either: the functions of `CCParty` that nothing calls
///   directly are its table's (0x00B05DBC) `FindItemByTag` 0x0062EC80, `GetOwnerId` 0x00639DA0, `GetItemLocation`
///   0x0062EC90, `OnItemAdded` 0x006313A0 and `OnItemRemoved` 0x00631470, its `Clone` and its message handlers,
///   and none takes a move, so its slot +0x10 is the base's.
///
/// The move itself runs with the flags' bit 3 ([`ADD_ITEM_TO`]) set (0x00762CA2, put back at 0x00762D1C), which no
/// rule ported reads.
pub(crate) fn move_into(game: &mut Game<'_>, item: u32, to: u32) -> bool {
    if game.world.item(item).is_none() {
        return false;
    }
    with_flags(game, ADD_ITEM_TO, |game| move_item_to(game, item, to))
}

/// Move as much as fits. On a partial merge, `ItemMove::MoveItemsTo` (0x00762FB0)
/// returns the displaced remainder to its holder. A refusal before removal leaves it in place.
pub(crate) fn move_items_to(game: &mut Game<'_>, item: u32, holder: u32, to: u32) -> bool {
    // Improvement over the exe. Removing the last stack empties the bag immediately
    // (0x0074FC60), which can queue its destruction before a remainder is returned.
    // Split off only what fits so the source still holds the rest during its callbacks.
    let partial = partial_count(game, item, to);
    let moving = match partial {
        None => item,
        Some(0) => return false,
        Some(count) => {
            let Some((Some(split), _)) = super::take_count(game, item, count) else {
                return false;
            };
            split
        }
    };
    let done = move_into(game, moving, to);
    if !done && game.world.item(moving).is_some_and(|i| i.owner == OBJECT_INVALID) {
        move_into(game, moving, holder);
    }
    done && partial.is_none()
}

/// `ItemLocation::MoveItemTo` (0x00762990) into `to`'s inventory, as [`move_into`] calls it (CALL 0x00762CCA)
/// with an item that exists: whether the move was done. A move into a creature's equipment, whose slot and set the
/// add asks, is the equipment's part ([`crate::game::items::equipment::equip_move`]).
fn move_item_to(game: &mut Game<'_>, item: u32, to: u32) -> bool {
    // A destination that is not an object ends the move at the default ItemMove, nothing removed (the jump at
    // 0x00762A20).
    if to == OBJECT_INVALID || game.world.get(to).is_none() {
        return false;
    }
    // The place asked for is found before anything moves (`FindLocationForOrInvalid` 0x00761340, CALL 0x00762CBD in
    // `MoveItemToSlot`), the item still in its list and its own entry not passed by (0x007CA5E0): where it is the
    // first entry it stacks or merges with, the place is its own.
    let pack = game.world.pack_of(to);
    let held_at = game
        .world
        .holdings(pack)
        .and_then(|o| o.inventory.iter().position(|&i| i == item));
    let own_place = held_at.is_some() && {
        let list = ListItemLocation::of(stacking::records(game.world, game.tables), to, item);
        list.find_location_for(item).index == held_at
    };
    // A move done with nothing moved (0x00762A64) needs the item's location to be the one it goes to (`CMP [ESI+0x4E8],
    // EDI` at 0x00762A26) and its place there the one asked for (`SameKey`, the location's slot +0x20 at 0x00762A48; a
    // list's compares the indices, 0x007CA5C0). The test is the location, not the holder: an item `to` wears is in its
    // equipment and moves. And an `Inventory` (a creature's, the party's) is never an item's location: its `Add`
    // (0x00740950) hands the item to its Backpack or PlotItems, and `ItemLocation::Add` (0x00762240) stores that list
    // in the item's +0x4E8. So only in a repository (a placeable's, a store's: the list itself) is such a move done at
    // once; an item moved into the inventory that holds it is taken out and added again, its holder told of both.
    if own_place && !game.world.is_inventory(to) {
        return true;
    }
    if !can_add(game.world, game.tables, to, item) {
        return false;
    }
    let before = game.world.item(item).map(|i| (i.stack, i.props.stacking_group));
    take_item(game, item);
    let added = add_recipe(game, item, to) || add_to_money(game, item, to) || add_to_location(game, item, to);
    // The add is given the place found before the item left (`TryAddItem(removed.item, location, *key)`, 0x00762AEE),
    // not one found anew: an item whose place was its own, and which no stack took any of (`ItemLocation::Add`
    // 0x00762240 tries only the entry now at that index), goes back in at its old index (`InsertItem` 0x007CAC30) in
    // its old stacking group, the list in the order it had.
    if let (true, Some(at), Some((stack, group))) = (own_place, held_at, before) {
        put_back(game.world, pack, item, at, stack, group);
    }
    // The move's answer is the add's (`TryAddItem`'s record copied at 0x00762B06): false only when `add_to_location`
    // refused the rest of an item merged in part; an `INVENTORY_ADDED` handler that detaches/queues destruction of the
    // acquired item (e.g. a codex note's `DestroyObject(oItem, 0)`) does not turn a completed add into a failure.
    added
}

/// An item added again to the list of `pack` it had left, put where the place found before it left says: at the index
/// `at` it had, in the stacking group `group` it had (`ListItemLocation::InsertItem` 0x007CAC30 with the location
/// [`move_item_to`] asked for, whose index and group were the item's own). Nothing where a stack took some of it (its
/// stack is no longer `stack`) or it is not in the list.
fn put_back(world: &mut World, pack: u32, item: u32, at: usize, stack: i32, group: f32) {
    if world.item(item).is_none_or(|i| i.stack != stack) {
        return;
    }
    let Some(o) = world.holdings_mut(pack) else { return };
    let Some(now) = o.inventory.iter().position(|&i| i == item) else {
        return;
    };
    o.inventory.remove(now);
    o.inventory.insert(at.min(o.inventory.len()), item);
    if let Some(i) = world.item_mut(item) {
        i.props.stacking_group = group;
    }
}

/// `body` run with the bits `bits` or'd into the global item flags, which are put back after.
/// It takes the game because it runs its body's rules, which run scripts.
pub(crate) fn with_flags<R>(game: &mut Game<'_>, bits: u32, body: impl FnOnce(&mut Game<'_>) -> R) -> R {
    let flags = game.world.inventory_flags().0;
    game.world.inventory_flags_mut().0 |= bits;
    let out = body(game);
    game.world.inventory_flags_mut().0 = flags;
    out
}

/// The add of one item with no holder into `to` (`Inventory::Add` 0x00740950, then `ItemLocation::Add` 0x00762240), in
/// the exe's order:
/// 1. an `Inventory` routes first: a recipe is learnt and deleted ([`add_recipe`]); copper that is not a plot item,
///    into the party's inventory, is added whole to the party's money and deleted (0x00740A01-0x00740A56). Neither
///    branch reaches the owner: no event, no notice;
/// 2. the item is merged onto the stacks of its list ([`merge_onto`](crate::game::items::stacking::merge_onto)). Merged
///    whole, it is asked its destroy (its slot 0x198 with 0 at 0x00762354 and 0x007624B0,
///    [`for_script_destroy_object`](super::for_script_destroy_object): queued) and the owner is told of the stack that
///    took the last of it (0x00762589);
/// 3. merged in part, the rest is tried again at a place found anew (`TryAddItem` 0x00762010, CALL at 0x007623A4), so
///    the room is asked again ([`can_add`]): a list with no room refuses the rest, which is left in no place, and the
///    owner is told nothing (the jump to 0x007625AD);
/// 4. otherwise it is placed where the list's `FindLocationFor` says (`ListItemLocation::InsertItem` 0x007CAC30: before
///    the entry it is alike, or at the end), taking that place's stacking group;
/// 5. the owner is told ([`tell_owner_added`](crate::game::items::owner_told::tell_owner_added)).
///
/// Answers whether the item is now in the place, itself or in a stack (true); false when it was consumed as money or a
/// recipe, or its rest refused.
///
/// Of `ItemLocation::Add` not here: the occupant put out of a slot (0x007624EB to 0x00762539) is the equipment's
/// ([`equip`](crate::game::items::equipment::equip)); the refused rest pushed on the move's list of items left over
/// (+0x20, `TryAddItem` 0x007620D7) is the callers' to read; the room asked for a plot item's or copper's rest is the
/// backpack's exemption, their own lists' limit (+0x28) not being kept.
pub(crate) fn add_item(game: &mut Game<'_>, item: u32, to: u32) -> bool {
    if add_recipe(game, item, to) || add_to_money(game, item, to) {
        return false;
    }
    add_to_location(game, item, to)
}

/// Steps 2 to 5 of [`add_item`] alone: a location's own add (`ItemLocation::Add` 0x00762240, as
/// `ItemLocation::AddItemFindingPlace` 0x00761940 reaches it), with no `Inventory` routing, so a recipe or copper added
/// so stays an item. The craft adds its product so (0x0074014F).
pub(crate) fn add_to_location(game: &mut Game<'_>, item: u32, to: u32) -> bool {
    let stack = game.world.item(item).map_or(0, |i| i.stack);
    if let Some(stack) = stacking::merge_onto(game.world, game.tables, to, item) {
        // The item merged whole is asked its destroy (slot 0x198 with 0 at 0x00762354 and 0x007624B0): held by
        // nothing, it is an object until its event 0xB is delivered.
        super::for_script_destroy_object(game, item, 0);
        owner_told::tell_owner_added(game, to, stack);
        return true;
    }
    let merged_in_part = game.world.item(item).is_some_and(|i| i.stack != stack);
    if merged_in_part && !can_add(game.world, game.tables, to, item) {
        return false;
    }
    insert_item(game.world, game.tables, to, item);
    owner_told::tell_owner_added(game, to, item);
    true
}

/// `Inventory::Add`'s money branch (0x00740A01-0x00740A56): copper that is not a plot item (a plot item goes to the
/// plot items first, the JZ at 0x007409CA, so plot copper stays an item) into the party's inventory raises the party's
/// money by its stack and is deleted. Whether it was.
fn add_to_money(game: &mut Game<'_>, item: u32, to: u32) -> bool {
    let party = game.world.party();
    let Some(stack) = game
        .world
        .item(item)
        .filter(|i| i.base_item == COPPER && !i.plot)
        .map(|i| i.stack)
    else {
        return false;
    };
    if game.world.pack_of(to) != party {
        return false;
    }
    game.world.purse_add(party, stack);
    game.world.destroy(item);
    true
}

/// `ListItemLocation::InsertItem` (0x007CAC30). Insert at the index returned
/// by FindLocationFor and copy its group, including zero. The store selects
/// items by this group.
fn insert_item(world: &mut World, tables: &dyn Data, to: u32, item: u32) {
    let place = ListItemLocation::of(stacking::records(world, tables), to, item).find_location_for(item);
    place_in(world, to, item, place.index);
    if let Some(i) = world.item_mut(item) {
        i.props.stacking_group = place.group;
    }
}

/// `Inventory::Add`'s recipe branch (0x00740950, 0x00740A5E to 0x00740A80; DAOLib dev/ITEMS.md): an item not plot
/// (+0x2C4 clear: a plot one goes to the plot items first) whose base item (the data tree's `BaseItemID`, +0x4EC, which
/// the item's registration 0x007546F0 sets from +0x464) is 0x6C, a recipe, is not placed: `Inventory::LearnRecipe`
/// (0x007408B0) appends its recipe id (+0x670, the data tree's `RecipeID`, which the template's CraftingRecipeID gives)
/// to the Inventory's list at +0x38 unless the list has it (0x00768B80, the find), then the item is deleted (vtable
/// slot 0 with 1) and the add answers as copper's does (record +0x1C 0, bytes +0 and +0x30 1); the list's notify is its
/// vtable +0x24. The branch has no owner test (unlike copper's): a pool member's Inventory is the party's, a creature
/// outside the pool has its own (each object's own list, [`crate::game::crafting::learn_recipe`]). An `Inventory` is
/// made only for a creature (+0xBF0: 0x006A29A0, 0x006B4070) and the party (`CCParty` 0x0063A3C0), so a placeable or a
/// store keeps a recipe as an item. The branch makes no call to the possessor's OnItemAdded (0x00763390, which raises
/// INVENTORY_ADDED) nor to the Backpack (whose owner's OnItemAdded gives the "Items received" alert), so neither
/// follows, and a stack of recipes is one id. Answers whether the item was taken as a recipe.
fn add_recipe(game: &mut Game<'_>, item: u32, to: u32) -> bool {
    let Some((base, plot, id)) = game
        .world
        .item(item)
        .map(|i| (i.base_item, i.plot, i.props.crafting_recipe))
    else {
        return false;
    };
    if base != crate::game::crafting::BASE_ITEM_RECIPE || plot || !game.world.is_inventory(to) {
        return false;
    }
    let holder = game.world.pack_of(to);
    crafting::learn_recipe(game.world, holder, id);
    game.world.destroy(item);
    true
}

/// The party's OnItemRemoved (0x00631470), last of it: the item's ability taken from the pool's members
/// (`RemoveItemAbilityFromMembers` 0x0062FB40), after the INVENTORY_REMOVED events it raises; not for an item with no
/// ability (the compare with 200000 at 0x006314B9). Nothing for an item that was not the party's.
pub(crate) fn forget_party_item_ability(game: &mut Game<'_>, owner: u32, item: u32) {
    if owner == game.world.party()
        && let Some(ability) = game.world.item(item).map(|i| i.ability)
        && crate::game::items::can_use::has_item_ability(ability)
        && let Some(o) = game.world.get(item)
    {
        let tag = o.tag.clone();
        crate::game::party::item_abilities::remove_item_ability_from_members_in(game, item, ability, &tag); // CALL 0x006314C4
    }
}
