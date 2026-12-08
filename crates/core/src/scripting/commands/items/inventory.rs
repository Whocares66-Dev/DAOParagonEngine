//! The inventory script commands' handlers (the items a creature holds: created, moved, counted, removed, equipped,
//! stored), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::effects::shimmer;
use crate::game::items::inventory::{self, InventoryList};
use crate::game::items::script_commands::MAX_INVENTORY;
use crate::game::items::{NO_ALERT, NO_CAN_ADD, NO_WRAPPER_CHECK, OPTION_BACKPACK, OPTION_EQUIPPED, active_set};
use crate::game::party::selection;
use crate::game::party::stored_items::StoredItem;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::{objects_array, opt_bool, opt_int};
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `o`, or for OBJECT_INVALID the controlled creature (`GetControlledCreatureId` 0x005D5CA0), as the inventory's size
/// commands take their object.
fn or_controlled(world: &World, o: u32) -> u32 {
    if o == OBJECT_INVALID {
        selection::controlled(world.party_state())
    } else {
        o
    }
}

fn carried_items(world: &World, owner: u32) -> &[u32] {
    if world.holdings(owner).is_some() {
        world.backpack(owner)
    } else {
        &[]
    }
}

fn equipped_items(world: &World, owner: u32) -> impl Iterator<Item = u32> + '_ {
    world
        .holdings(owner)
        .into_iter()
        .flat_map(|h| h.equipped.values().chain(h.weapon_sets.values()))
        .copied()
}

/// Walk the backpack, then the plot list, keeping the order within each location.
fn inventory_items(world: &World, owner: u32, ignore_plot: bool) -> impl Iterator<Item = u32> + '_ {
    let carried = carried_items(world, owner);
    let inventory = world.is_inventory(owner);
    let backpack = carried.iter().copied().filter(move |&item| {
        (!inventory && !ignore_plot)
            || world
                .item(item)
                .is_none_or(|data| InventoryList::of(data) == InventoryList::Backpack)
    });
    let plot = (inventory && !ignore_plot)
        .then_some(carried)
        .into_iter()
        .flatten()
        .copied()
        .filter(|&item| {
            world
                .item(item)
                .is_some_and(|data| InventoryList::of(data) == InventoryList::PlotItems)
        });
    backpack.chain(plot)
}

impl Functions<'_> {
    pub(crate) fn get_max_inventory_size(&self, m: &mut Machine) -> Result<(), String> {
        // GetMaxInventorySize (0x0066C2A0, inventory.md): the backpack's size (the Inventory +0xBF0's Backpack +0x8,
        // its +0x28), the party's for a pool member, for a creature; -1 for anything else. OBJECT_INVALID is the
        // controlled creature (`GetControlledCreatureId` 0x005D5CA0 at 0x0066C2D5), not the hero: with none
        // controlled the -1 it answers is no creature, and the command -1.
        let o = or_controlled(self.game.world, m.pop_object()?);
        let creature = self.is_creature(o);
        m.push(Value::Int(if creature { self.game.world.max_slots(o) } else { -1 }));
        Ok(())
    }

    // SetMaxInventorySize 0x0066C340: handler (DAOLib dev/script_commands)
    pub(crate) fn set_max_inventory_size(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetMaxInventorySize (0x0066C340, the set `ListItemLocation::SetMaxInventorySize` 0x007CA4F0 at 0x0066C3E2):
        // the size popped first, then the object; clamped to 1..125; the creature's backpack (Inventory +0xBF0,
        // Backpack +0x8), the party's for a pool member; anything not a creature nothing. OBJECT_INVALID is the
        // controlled creature (`GetControlledCreatureId` 0x005D5CA0 at 0x0066C394), not the hero: with none
        // controlled nothing is set. Nothing is dropped when the size falls below the count.
        let size = m.pop_int()?;
        let o = or_controlled(self.game.world, m.pop_object()?);
        if self.is_creature(o) {
            let pack = self.game.world.pack_of(o);
            if let Some(p) = self.game.world.holdings_mut(pack) {
                p.purse.max_slots = size.clamp(1, MAX_INVENTORY);
            }
        }
        Ok(())
    }

    pub(crate) fn get_items_in_inventory(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetItemsInInventory (COMMAND_GETITEMSININVENTORY 0x00672410): pops the object, nGetItemsOptions, the base
        // type (0 any, else the item's +0x464), the tag ("" any; compared exactly, case and all) and, when the call
        // has five arguments, bIgnorePlotItems. By the object's type: a creature lists its equipment when the
        // option is above 0 (1 all, 2 equipment only), then its Inventory unless the option is 2: with
        // bIgnorePlotItems the backpack location alone (+0x8; plot items and copper have locations of their own),
        // else the whole Inventory, which `Inventory::CreateIterator` 0x00740530 makes of the Backpack (+0x4) and the
        // PlotItems (+0x14) alone: the Money is never listed, so a copper item is left out either way, unless it is a
        // plot item, which `Inventory::FindLocationFor` 0x0073F710 keeps in the PlotItems (the plot byte tested first);
        // the backpack as Paragon keeps it holds all three lists, each item's own list being
        // `InventoryList::of`. A placeable's inventory or a store's
        // items are listed by the tag alone, whatever the option, base type and plot flag. Any other object: none.
        let o = m.pop_object()?;
        let option = m.pop_int()?;
        let base = m.pop_int()?;
        let tag = m.pop_string()?;
        // GetItemsInInventory 180 (0x00672410): bIgnorePlotItems is popped for more than 4 arguments alone
        // (`006724F7`), else 0.
        let ignore_plot = opt_bool(m, args, 5, false)?;
        let world = &*self.game.world;
        let matches_tag = |object: &crate::world::state::object::Object| tag.is_empty() || *object.tag == *tag;
        let items = match world.get(o).map(|o| o.kind) {
            Some(ObjectType::Creature) => {
                let equipped = (option > 0).then(|| equipped_items(world, o)).into_iter().flatten();
                let backpack = (option != OPTION_EQUIPPED)
                    .then(|| inventory_items(world, o, ignore_plot))
                    .into_iter()
                    .flatten();
                // Each item: the base type (the item's +0x464 as a word, 0x006725D1) when one is asked, then the tag.
                objects_array(equipped.chain(backpack).filter(|&i| {
                    world.get(i).is_some_and(|object| {
                        (base == 0 || world.item(i).is_some_and(|d| d.base_item == base)) && matches_tag(object)
                    })
                }))
            }
            Some(ObjectType::Placeable | ObjectType::Store) => objects_array(
                carried_items(world, o)
                    .iter()
                    .copied()
                    .filter(|&i| world.get(i).is_some_and(matches_tag)),
            ),
            _ => objects_array([]),
        };
        m.push(items);
        Ok(())
    }

    // EquipItem 0x0065CDA0: handler (DAOLib dev/script_commands)
    pub(crate) fn equip_item(&mut self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let item = m.pop_object()?;
        let slot = m.pop_int()?;
        let set = m.pop_int()?;
        let done = crate::game::items::equipment::equip(&mut self.game, creature, item, slot, set);
        m.push(Value::Int(done.into()));
        Ok(())
    }

    pub(crate) fn unequip_item(&mut self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let item = m.pop_object()?;
        // UnequipItem 0x0065CDA0: `CCCreature::Unequip(item)` on the creature, whatever holds the item (0x006B7690).
        let done = crate::game::items::equipment::unequip(&mut self.game, creature, item);
        m.push(Value::Int(done.into()));
        Ok(())
    }

    pub(crate) fn create_item_on_object(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let resref = m.stack_pop_resource()?; // StackPopResource, 0x00673690
        let target = m.pop_object()?;
        let count = m.pop_int()?;
        let tag = m.pop_string()?;
        let suppress = m.pop_int()? != 0;
        let droppable = opt_bool(m, args, 6, true)?;
        // The global inventory flags 0x10, or 0x14 with bSuppressNotification, around the adds (0x00673630,
        // DAOLib dev/ITEMS.md): 0x4 keeps the party's "Items received" alert back (OnItemAdded 0x006313A0).
        let bits = if suppress { NO_CAN_ADD | NO_ALERT } else { NO_CAN_ADD };
        // Nothing is made in a run with no valid OBJECT_SELF (the implementer's flag tested with the count,
        // `selfValid == 1 && count > 0`): the answer is OBJECT_INVALID.
        // The made list's back (`VectorBackOrDefault` 0x0066DF50 at 0x0067385E), or OBJECT_INVALID (EBX, 0x00673767).
        let last = if m.self_valid() {
            crate::game::items::inventory::with_flags(&mut self.game, bits, |game| {
                crate::game::items::inventory::create_items(game, &resref, target, count, &tag, droppable)
            })
        } else {
            OBJECT_INVALID
        };
        m.push(Value::Object(last)); // StackPushObject, 0x006738B9
        Ok(())
    }

    pub(crate) fn load_items_from_template_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let template = m.pop_string()?;
        let replace = m.pop_int()? != 0;
        crate::game::items::inventory::load_items_from_template(&mut self.game, creature, &template, replace);
        Ok(())
    }

    pub(crate) fn remove_item_command(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let item = m.pop_object()?;
        // REMOVEITEMFROMINVENTORY 0x0066C400 (RemoveItem): the count is popped for 2 or more arguments alone, else it
        // stays -1, the whole item (`CMP argc,2 / JL` at 0x0066C45D, the -1 set at 0x0066C455).
        let n = opt_int(m, args, 2, -1)?;
        crate::game::items::inventory::remove_item(&mut self.game, item, n);
        Ok(())
    }

    pub(crate) fn remove_items_by_tag(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // RemoveItemsByTag (0x006660C0): the possessor's `TakeItemsByTag`, and the move it answers destroyed
        // (`ItemMove::DestroyDisplacedItems`, `for_script_remove_items_by_tag` 0x007621E0 at 0x006661AF).
        let o = m.pop_object()?;
        let tag = m.pop_string()?;
        // The count is popped for 3 or more arguments alone, else it stays -1, all (`CMP argc,3 / JL` at 0x00666161).
        let n = opt_int(m, args, 3, -1)?;
        // The tag match is exact (`std::operator==` in `ItemLocation::RemoveByTag` 0x00761B30); `held_by_tag_in`
        // ignores case.
        let exact = |f: &Self, option| {
            let mut items = crate::game::items::inventory::held_by_tag_in(f.game.world, o, &tag, option);
            items.retain(|&i| f.game.world.get(i).is_some_and(|i| *i.tag == *tag));
            items
        };
        let mut matches = exact(self, OPTION_BACKPACK); // the slot-8 call at 0x006661A1
        let moved = if self.game.world.is_inventory(o) {
            // `Inventory::RemoveByTag` (0x00740430), a creature's or the party's: the Backpack's (+0x8) first
            // (0x007404A1); the PlotItems' (+0x18) where that one fell short or for all (0x007404A3..0x007404BE), asked
            // the whole count again (0x007404CF), its items appended (0x007404ED) but not its count. The Money (+0x28)
            // is never walked.
            let mut plot = Vec::new();
            matches.retain(|&i| match self.game.world.item(i).map(InventoryList::of) {
                Some(InventoryList::Backpack) => true,
                Some(InventoryList::Money) => false,
                _ => {
                    plot.push(i);
                    false
                }
            });
            let (mut moved, taken, success) = inventory::remove_by_tag(&mut self.game, &matches, n);
            if !success || n == -1 {
                moved.extend(crate::game::items::inventory::remove_by_tag(&mut self.game, &plot, n).0);
            }
            // `CCCreature::TakeItemsByTag` (0x006B3410): short of `n`, the equipment's move for the rest is answered in
            // place of the Inventory's (0x006B34CF), whose items are out of their lists and destroyed by no one.
            if self.is_creature(o) && taken < n {
                let worn = exact(self, OPTION_EQUIPPED);
                moved = crate::game::items::inventory::remove_by_tag(&mut self.game, &worn, n - taken).0;
            }
            moved
        } else {
            // A placeable's or a store's one list (`ItemPossessor::TakeItemsByTag` 0x00763070).
            crate::game::items::inventory::remove_by_tag(&mut self.game, &matches, n).0
        };
        crate::game::items::inventory::for_script_remove_items_by_tag(&mut self.game, moved);
        Ok(())
    }

    pub(crate) fn count_items_by_tag(&self, m: &mut Machine) -> Result<(), String> {
        // CountItemsByTag (0x00666210, inventory.md): a stack counts its size where the
        // item stacks, else 1; a creature's backpack and equipment. A placeable's, a store's and the party's
        // (`ItemPossessor::CountItemsByTag` 0x007630D0, `TakeItemsByTag` 0x00763070) go to its one inventory, a
        // possessor with none answering 0 and an empty move: the same walk over what it holds.
        let o = m.pop_object()?;
        let tag = m.pop_string()?;
        let count = crate::game::items::inventory::held_by_tag(self.game.world, o, &tag)
            .into_iter()
            .map(|i| crate::game::items::inventory::count_of(self.game.world, self.game.tables(), i))
            .sum();
        m.push(Value::Int(count));
        Ok(())
    }

    pub(crate) fn get_item_possessed_by(&self, m: &mut Machine) -> Result<(), String> {
        // GetItemPossessedBy (0x0065CBA0, inventory.md): the first in the backpack, else in
        // the equipment.
        let o = m.pop_object()?;
        let tag = m.pop_string()?;
        // Nothing is looked for in a run with no valid OBJECT_SELF (`CMP [ECX+4], 1`, the implementer's flag): the
        // answer stays OBJECT_INVALID.
        if !m.self_valid() {
            m.push(Value::Object(OBJECT_INVALID));
            return Ok(());
        }
        // The match is exact and case-sensitive: `Backpack::FindByTag` tests `std::operator==` of the item's tag
        // (+0xB8) with the string (0x0065CC62). A creature's search
        // (`CCCreature::FindItemByTag` 0x006A2E60) walks its Inventory (+0x7B0) by the Inventory's iterator
        // (`ItemIteratorHandle` 0x007641D0, slot +0x5C, `Inventory::CreateIterator` 0x00740530): the Backpack's items,
        // then the PlotItems', so a plot item is found after every other; only then its equipment (+0x7A0, 0x006A2E7F).
        // The iterator is made of those two lists alone (0x00740566, 0x00740582): the Money's copper (+0x28) is never
        // walked, so a copper item the pack holds is not found (a plot one is a PlotItems' item, and is).
        // The party object's search (`CCParty::FindItemByTag` 0x0062EC80) is the same walk of its Inventory and
        // nothing more: its item possessor is the party's +0x70 (built at 0x0063A41E), so the pointer it reads at
        // +0x19C is the party's +0x20C, the Inventory itself (stored at 0x0063A9AC). A placeable's
        // (`CCPlaceable::FindItemByTag` 0x0074CFA0) and a store's (`Store::FindItemByTag` 0x007EB4E0) walk their one
        // list as it is.
        let world = &*self.game.world;
        let matches_tag = |&i: &u32| world.get(i).is_some_and(|object| *object.tag == *tag);
        let first = inventory_items(world, o, false)
            .chain(equipped_items(world, o))
            .find(matches_tag);
        m.push(Value::Object(first.unwrap_or(OBJECT_INVALID)));
        Ok(())
    }

    // MoveItem 0x00665EF0: handler (DAOLib dev/script_commands)
    pub(crate) fn move_item(&mut self, m: &mut Machine) -> Result<(), String> {
        // MoveItem (0x007633F0, inventory.md): the source and target must be possessors and
        // the item an item; the whole stack is taken from wherever it is, the source only
        // checked to exist.
        let from = m.pop_object()?;
        let to = m.pop_object()?;
        let item = m.pop_object()?;
        if crate::game::items::inventory::possessor(self.game.world, from)
            && crate::game::items::inventory::possessor(self.game.world, to)
            && self.game.world.item(item).is_some()
        {
            // g_inventoryFlags (0x00C371B4) is OR'd with 0x10 (NO_CAN_ADD) around ForScript_MoveItem and restored
            // (0x00665FCF); the move is `ForScript_MoveItem`'s call at 0x00665FE4, whose `MoveItemToSlot` is called at
            // 0x00763462.
            crate::game::items::inventory::with_flags(&mut self.game, NO_CAN_ADD, |game| {
                crate::game::items::inventory::move_into(game, item, to)
            }); // MoveItemToSlot's call, 0x00763462
        }
        Ok(())
    }

    // StorePartyInventory 0x00665CF0: handler (DAOLib dev/script_commands)
    pub(crate) fn store_party_inventory(&mut self, m: &mut Machine) -> Result<(), String> {
        // StorePartyInventory (0x00638D10, inventory.md): the party's Backpack list into a placeable, each item
        // noted in the party's map (+0x434) as the party's, {party, 0, 0}; then the placeable made interactive.
        // The location walked and moved is the party Inventory's (+0x20C) Backpack at +0x8 (0x00638D4E..0x00638D5C),
        // not the whole Inventory: its PlotItems (+0x18) and Money (+0x28) are neither walked nor moved, so a plot
        // item and copper stay, unnoted; what is worn is a separate location and stays too.
        let chest = m.pop_object()?;
        if !crate::game::items::inventory::is_placeable(self.game.world, chest) {
            return Ok(());
        }
        let party = self.game.world.party();
        let mut items: Vec<u32> = crate::game::items::inventory::held(self.game.world, party, OPTION_BACKPACK);
        items.retain(|&i| {
            self.game
                .world
                .item(i)
                .is_some_and(|d| InventoryList::of(d) == InventoryList::Backpack)
        });
        // Every item the Backpack's iterator yields is noted first (0x00638D86..0x00638E0E), all before any moves.
        for &item in &items {
            self.game.world.party_state_mut().stored_items.insert(
                item,
                StoredItem {
                    owner: party,
                    slot: 0,
                    weapon_set: 0,
                },
            );
        }
        // Then the whole list moved under the inventory flags' 0x100 (0x00638E2E, restored at 0x00638E8A):
        // `ItemLocation::MoveAllItems` 0x00762E90, CALL at 0x00638E52, each item by `MoveItemToSlot` (0x00762D60).
        crate::game::items::inventory::with_flags(&mut self.game, NO_WRAPPER_CHECK, |game| {
            for item in items {
                crate::game::items::inventory::move_into(game, item, chest);
            }
        });
        // CCObject::SetObjectInteractive(1) 0x0069BA70, CALL at 0x00638E85
        shimmer::set_object_interactive(&mut self.game, chest, true);
        Ok(())
    }

    // StoreFollowerInventory 0x00665D50: handler (DAOLib dev/script_commands)
    pub(crate) fn store_follower_inventory(&mut self, m: &mut Machine) -> Result<(), String> {
        // StoreFollowerInventory (0x00638EB0, inventory.md): a follower's equipment, every
        // set's, into a placeable, each item noted with the follower, its slot and set; its
        // backpack (the party's) is left. UNEQUIP for the active set's items as they go, by the
        // Equipment remove callback (0x00797E20). The move-all (0x00762E90) gathers the items by
        // the location's iterator, the Equipment's (0x00797740, EquipmentItemIteratorImpl 0x00797510):
        // the live slots (+0x24), then set 0's and set 1's storage (+0x48, +0x68), so every set's go.
        let follower = m.pop_object()?;
        let chest = m.pop_object()?;
        if !crate::game::items::inventory::is_placeable(self.game.world, chest) || !self.is_creature(follower) {
            return Ok(());
        }
        let active = active_set(self.game.world, follower);
        let worn: Vec<(u32, i32, i32)> = self.game.world.holdings(follower).map_or(Vec::new(), |o| {
            o.equipped
                .iter()
                .map(|(&s, &i)| (i, s, active))
                .chain(o.weapon_sets.iter().map(|(&(set, s), &i)| (i, s, set)))
                .collect()
        });
        for (item, slot, set) in worn {
            self.game.world.party_state_mut().stored_items.insert(
                item,
                StoredItem {
                    owner: follower,
                    slot: slot as u32,
                    weapon_set: set as u32,
                },
            );
            crate::game::items::inventory::with_flags(&mut self.game, NO_WRAPPER_CHECK, |game| {
                crate::game::items::inventory::move_into(game, item, chest)
            });
        }
        shimmer::set_object_interactive(&mut self.game, chest, true); // CCObject::SetObjectInteractive(1) 0x0069BA70
        Ok(())
    }

    // RestorePartyInventory 0x00665DF0: handler (DAOLib dev/script_commands)
    pub(crate) fn restore_party_inventory(&mut self, m: &mut Machine) -> Result<(), String> {
        // RestorePartyInventory (0x00639070, inventory.md): the placeable's items noted
        // as the party's back into its backpack; what the player added,
        // or a member's stored equipment, stays.
        let chest = m.pop_object()?;
        if !crate::game::items::inventory::is_placeable(self.game.world, chest) {
            return Ok(());
        }
        let party = self.game.world.party();
        for item in crate::game::items::inventory::stored_in(self.game.world, chest, party) {
            crate::game::items::inventory::with_flags(&mut self.game, NO_WRAPPER_CHECK, |game| {
                crate::game::items::inventory::move_into(game, item, party)
            });
        }
        Ok(())
    }

    // RestoreFollowerInventory 0x00665E50: handler (DAOLib dev/script_commands)
    pub(crate) fn restore_follower_inventory(&mut self, m: &mut Machine) -> Result<(), String> {
        // RestoreFollowerInventory (0x00639290, inventory.md): the placeable's items noted
        // with the follower back to their slot and set, the slot's refusal not asked (g_inventoryFlags |= 0x100 at
        // 0x00639467).
        let follower = m.pop_object()?;
        let chest = m.pop_object()?;
        if !crate::game::items::inventory::is_placeable(self.game.world, chest) || !self.is_creature(follower) {
            return Ok(());
        }
        for item in crate::game::items::inventory::stored_in(self.game.world, chest, follower) {
            // Placed as a move is (0x00762990: the slot's test first, then out of the chest, then in): the chest's
            // removal is `CCPlaceable::OnItemRemoved` (0x0074FC60: REMOVED, the party forgets the item as
            // stored, the emptied check), which `take_item` is. The moves run with the inventory flags' 0x100 held
            // (NO_WRAPPER_CHECK: ItemLocation::CanAddChecked 0x007611A0 answers true while it is set, 0x0063942C), as
            // 346 and 347 run theirs, so an item the follower could no longer equip goes back all the same.
            if let Some(at) = self.game.world.party_state().stored_items.get(&item).copied() {
                let (slot, set) = (at.slot as i32, at.weapon_set as i32);
                crate::game::items::inventory::with_flags(&mut self.game, NO_WRAPPER_CHECK, |game| {
                    crate::game::items::inventory::take_item(game, item); // MoveItemTo's RemoveItem call, 0x00762AC5
                    crate::game::items::equipment::equip(game, follower, item, slot, set);
                });
            }
        }
        Ok(())
    }

    // MoveAllItems 0x00666020: handler (DAOLib dev/script_commands)
    pub(crate) fn move_all_items(&mut self, m: &mut Machine) -> Result<(), String> {
        // `ScriptBackend::ForScript_MoveAllItems` (0x00763570), called on the target's possessor with the source's
        // id: the source's item location (slot +0x18, CALL at 0x007635CF) moved into the target's (0x007635DF) by
        // `ItemLocation::MoveAllItems` (0x00762E90 at 0x00763608): the Inventory's Backpack and PlotItems for a
        // creature or the party, never its copper; what is equipped is a separate location and stays.
        let from = m.pop_object()?;
        let to = m.pop_object()?;
        // The handler (0x00666020) moves nothing unless both are item possessors (GetItemPossessorById 0x005D5C20,
        // the JZs at 0x0066608A and 0x0066608E): an area or an item, as source or target, is left as it is. One
        // object as both is not refused: each of its items is moved into the location that holds it
        // (`ItemLocation::MoveAllItems` 0x00762E90 copies the list first), which an inventory's items leave and join
        // again.
        if crate::game::items::inventory::possessor(self.game.world, from)
            && crate::game::items::inventory::possessor(self.game.world, to)
        {
            for item in crate::game::items::inventory::location_items(self.game.world, from) {
                crate::game::items::inventory::move_into(&mut self.game, item, to);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
