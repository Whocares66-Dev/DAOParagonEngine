//! The inventory script commands' handlers (the items a creature holds: created, moved, counted, removed, equipped, stored), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::effects::shimmer;
use crate::game::items::inventory::InventoryList;
use crate::game::items::script_commands::MAX_INVENTORY;
use crate::game::items::stacking;
use crate::game::items::{NO_ALERT, NO_CAN_ADD, NO_WRAPPER_CHECK, OPTION_BACKPACK, OPTION_EQUIPPED, active_set};
use crate::game::party::selection;
use crate::game::party::stored_items::StoredItem;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn get_max_inventory_size(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetMaxInventorySize (0x0066C2A0, inventory.md): the backpack's size (the Inventory +0xBF0's Backpack +0x8,
        // its +0x28), the party's for a pool member, for a creature; -1 for anything else. OBJECT_INVALID is the
        // controlled creature (`GetControlledCreatureId` 0x005D5CA0 at 0x0066C2D5), not the hero: with none
        // controlled the -1 it answers is no creature, and the command -1.
        let o = m.pop_object()?;
        let o = if o == OBJECT_INVALID {
            selection::controlled(self.game.world)
        } else {
            o
        };
        let creature = self.game.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature);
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
        let o = m.pop_object()?;
        let o = if o == OBJECT_INVALID {
            selection::controlled(self.game.world)
        } else {
            o
        };
        if self.game.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature) {
            let pack = self.game.world.pack_of(o);
            if let Some(p) = self.game.world.holdings_mut(pack) {
                p.purse.max_slots = size.clamp(1, MAX_INVENTORY);
            }
        }
        Ok(())
    }

    pub(crate) fn get_items_in_inventory(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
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
        // GetItemsInInventory 180 (0x00672410): bIgnorePlotItems is popped for more than 4 arguments alone (`006724F7`), else 0.
        let ignore_plot = (if args > 4 { m.pop_int()? } else { 0 }) != 0;
        let matches_tag = |object: &crate::world::state::object::Object| tag.is_empty() || *object.tag == *tag;
        let found: Vec<u32> = match self.game.world.get(o).map(|o| o.kind) {
            Some(ObjectType::Creature) => {
                let equipped = if option > 0 {
                    crate::game::items::inventory::held(self.game.world, o, OPTION_EQUIPPED)
                } else {
                    Vec::new()
                };
                let backpack = if option != OPTION_EQUIPPED {
                    // The Inventory attribute (+0xBF0, 0x00672660). Without bIgnorePlotItems its iterator
                    // (`Inventory::CreateIterator` 0x00740530): the Backpack's items, then the PlotItems', no Money.
                    let mut listed = crate::game::items::inventory::location_items(self.game.world, o);
                    if ignore_plot {
                        // The Inventory's Backpack (+0x8) alone, iterated by itself (0x00672676).
                        listed.retain(|&i| {
                            crate::game::items::inventory::item(self.game.world, i)
                                .is_none_or(|d| InventoryList::of(d) == InventoryList::Backpack)
                        });
                    }
                    listed
                } else {
                    Vec::new()
                };
                // Each item: the base type (the item's +0x464 as a word, 0x006725D1) when one is asked, then the tag.
                let wanted = |i: u32| {
                    let Some(object) = self.game.world.get(i) else {
                        return false;
                    };
                    let data = object.item.as_ref();
                    (base == 0 || data.is_some_and(|d| d.base_item == base)) && matches_tag(object)
                };
                equipped.into_iter().chain(backpack).filter(|&i| wanted(i)).collect()
            }
            Some(ObjectType::Placeable | ObjectType::Store) => {
                crate::game::items::inventory::held(self.game.world, o, OPTION_BACKPACK)
                    .into_iter()
                    .filter(|&i| self.game.world.get(i).is_some_and(matches_tag))
                    .collect()
            }
            _ => Vec::new(),
        };
        m.push(Value::array(0x43, found.into_iter().map(Value::Object).collect()));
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
        let droppable = (if args >= 6 { m.pop_int()? } else { 1 }) != 0;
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
        // REMOVEITEMFROMINVENTORY 0x0066C400 (RemoveItem): the count is popped for 2 or more arguments alone, else it stays
        // -1, the whole item (`CMP argc,2 / JL` at 0x0066C45D, the -1 set at 0x0066C455).
        let n = if args >= 2 { m.pop_int()? } else { -1 };
        crate::game::items::inventory::remove_item(&mut self.game, item, n);
        Ok(())
    }

    pub(crate) fn remove_items_by_tag(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // RemoveItemsByTag (0x006660C0, inventory.md; `ForScript_RemoveItemsByTag` 0x007621E0 drops the collected
        // list: each item's slot +0x198 with 0, then the list is cleared; the matches are gathered into an `ItemMove` and destroyed by 0x007621E0 at 0x006661AF, `for_script_remove_items_by_tag`; each location's loop is `ItemLocation::RemoveByTag`
        // 0x00761B30: the items whose tag matches, each `Remove`d for what is left of the count, stopping when it is
        // met; -1 is all): the backpack's first; the
        // equipment's only for an n given (not -1) the backpack did not fill. Each taken
        // as RemoveItem takes it.
        //
        // `CCCreature::RemoveItemsByTag` (0x006B3410): the backpack's `RemoveByTag` takes its matches out of
        // the backpack into one move; where it gave fewer than `n`, the equipment's gives the rest into a second, and
        // only the second is returned (0x006B34CF): the command destroys what it is returned, so the items taken from
        // the backpack in that case are out of it and destroyed by no one (0x006B350F drops the first move).
        let o = m.pop_object()?;
        let tag = m.pop_string()?;
        // RemoveItemsByTag 0x006660C0: the count is popped for 3 or more arguments alone, else it stays -1, all
        // (`CMP argc,3 / JL` at 0x00666161 skips the StackPopInteger).
        let mut n = if args >= 3 { m.pop_int()? } else { -1 };
        // `ItemLocation::RemoveByTag` (0x00761B30): only a count of -1 means all (`local_81 = count == -1`, 0x00761B9D); any
        // other negative count takes nothing, the loop ending at once as the count is not above the 0 taken (0x00761BFD).
        let all = n == -1;
        // The tag match is exact, `std::operator==` in `ItemLocation::RemoveByTag` 0x00761B30, reached by the slot-8 call at 0x006661A1; `held_by_tag_in` ignores case.
        let exact = |f: &Self, option| {
            let mut items = crate::game::items::inventory::held_by_tag_in(f.game.world, o, &tag, option);
            items.retain(|&i| f.game.world.get(i).is_some_and(|i| *i.tag == *tag));
            items
        };
        // `Inventory::RemoveByTag` (0x00740430), a creature's or the party's: the Backpack's (+0x8) `RemoveByTag` first
        // (0x007404A1); the PlotItems' (+0x18) only where that one fell short or for all (0x007404A3..0x007404BE), asked
        // the whole count again (EBX at 0x007404CF), its items appended to the move (0x007404ED) but not its count: the
        // move's +0x34 the creature compares with `n` is the Backpack's alone. The Money (+0x28, copper) is never walked.
        // A placeable's or a store's one list is all Backpack here.
        let inventory = self.game.world.is_inventory(o);
        let list_of = |f: &Self, i: u32| {
            let kind = crate::game::items::inventory::item(f.game.world, i).map(InventoryList::of);
            if inventory {
                kind
            } else {
                kind.map(|_| InventoryList::Backpack)
            }
        };
        let matches = exact(self, OPTION_BACKPACK); // the slot-8 call at 0x006661A1
        let (backpack, plot): (Vec<u32>, Vec<u32>) = matches
            .into_iter()
            .filter(|&i| list_of(self, i) != Some(InventoryList::Money))
            .partition(|&i| list_of(self, i) == Some(InventoryList::Backpack));
        let equipment = exact(self, OPTION_EQUIPPED);
        let in_backpack: i32 = backpack
            .iter()
            .filter(|&&i| !crate::game::items::equipment::is_made(self.game.world, i))
            .map(|&i| crate::game::items::inventory::item(self.game.world, i).map_or(0, |i| i.stack))
            .sum();
        let short = !all && in_backpack < n;
        // The move the command is handed and destroys (0x007621E0 at 0x006661AF), its items taken from their
        // holders by `ItemLocation::Remove` 0x007619E0 as they are gathered.
        let mut moved: Vec<u32> = Vec::new();
        if short {
            // A creature drops the Inventory's move for its equipment's (0x006B350F): what the Inventory took is
            // out of the pack and destroyed by no one. The party, a placeable and a store hand the move on as it
            // is (`ItemPossessor::TakeItemsByTag` 0x00763070), and the command destroys every item in it.
            let dropped = self.game.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature);
            let mut out = |f: &mut Self, item: u32| {
                crate::game::items::inventory::take_item(&mut f.game, item); // `ItemLocation::Remove` 0x007619E0 from `RemoveByTag`, 0x00761B30
                if !dropped {
                    moved.push(item);
                }
            };
            let taken: Vec<u32> = backpack
                .iter()
                .copied()
                .filter(|&i| !crate::game::items::equipment::is_made(self.game.world, i))
                .collect();
            for item in taken {
                out(self, item);
            }
            // The PlotItems' pass (0x007404D8) with the count as given, its items appended to the same move.
            let mut left = n;
            for &item in &plot {
                if left <= 0 {
                    break; // 0x00761BFD
                }
                let Some((stack, infinite)) =
                    crate::game::items::inventory::item(self.game.world, item).map(|i| (i.stack, i.props.infinite))
                else {
                    continue;
                };
                // `ItemLocation::Remove` 0x007619E0: an infinite item counts as 0x7FFFFFFF (0x00761A88); a count
                // below the stack splits that many off (0x00761AAE), else the whole item is taken.
                let have = if infinite { i32::MAX } else { stack };
                if left < have {
                    if let Some(copy) = stacking::split_off(&mut self.game, item, left) {
                        out(self, copy);
                    }
                    left = 0;
                } else {
                    out(self, item);
                    left -= stack;
                }
            }
            n -= in_backpack;
        }
        let destroyed = match (short, all) {
            (true, _) => Vec::new(),
            // For all the PlotItems' items follow the Backpack's (0x007404ED appends them).
            (false, true) => backpack.into_iter().chain(plot).collect(),
            // The Backpack filled the count: the PlotItems are not asked (JNZ at 0x007404BE).
            (false, false) => backpack,
        };
        for (item, worn) in destroyed
            .into_iter()
            .map(|i| (i, false))
            .chain(equipment.into_iter().map(|i| (i, true)))
        {
            // 0x00761BFD: `count <= taken` ends the walk (a count of 0 or any negative but -1).
            if (n <= 0 && !all) || (worn && all) {
                break;
            }
            let Some((taken, removed)) = crate::game::items::inventory::take_count(&mut self.game, item, n) else {
                continue;
            };
            moved.extend(taken);
            if n > 0 {
                n -= removed;
            }
        }
        crate::game::items::inventory::for_script_remove_items_by_tag(&mut self.game, moved); // 0x007621E0, CALL at 0x006661AF
        Ok(())
    }

    pub(crate) fn count_items_by_tag(&mut self, m: &mut Machine) -> Result<(), String> {
        // CountItemsByTag (0x00666210, inventory.md): a stack counts its size where the
        // item stacks, else 1; a creature's backpack and equipment. A placeable's, a store's and the party's
        // (`ItemPossessor::CountItemsByTag` 0x007630D0, `TakeItemsByTag` 0x00763070) go to its one inventory, a possessor
        // with none answering 0 and an empty move: the same walk over what it holds.
        let o = m.pop_object()?;
        let tag = m.pop_string()?;
        let count = crate::game::items::inventory::held_by_tag(self.game.world, o, &tag)
            .into_iter()
            .map(|i| crate::game::items::inventory::count_of(self.game.world, self.game.tables(), i))
            .sum();
        m.push(Value::Int(count));
        Ok(())
    }

    pub(crate) fn get_item_possessed_by(&mut self, m: &mut Machine) -> Result<(), String> {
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
        // (+0xB8) with the string (0x0065CC62), where `held_by_tag_in` ignores case. A creature's search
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
        let backpack = crate::game::items::inventory::held_by_tag_in(self.game.world, o, &tag, OPTION_BACKPACK);
        let backpack = if self.game.world.is_inventory(o) {
            let mut listed = crate::game::items::inventory::backpack_then_plot(self.game.world, backpack);
            listed.retain(|&i| {
                crate::game::items::inventory::item(self.game.world, i)
                    .is_none_or(|i| InventoryList::of(i) != InventoryList::Money)
            });
            listed
        } else {
            backpack
        };
        let first = backpack
            .into_iter()
            .chain(crate::game::items::inventory::held_by_tag_in(
                self.game.world,
                o,
                &tag,
                OPTION_EQUIPPED,
            ))
            .find(|&i| self.game.world.get(i).is_some_and(|i| *i.tag == *tag));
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
            && crate::game::items::inventory::item(self.game.world, item).is_some()
        {
            // g_inventoryFlags (0x00C371B4) is OR'd with 0x10 (NO_CAN_ADD) around ForScript_MoveItem and restored (0x00665FCF); the move is `ForScript_MoveItem`'s call at 0x00665FE4, whose `MoveItemToSlot` is called at 0x00763462.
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
            crate::game::items::inventory::item(self.game.world, i)
                .is_some_and(|d| InventoryList::of(d) == InventoryList::Backpack)
        });
        // Every item the Backpack's iterator yields is noted first (0x00638D86..0x00638E0E), all before any moves.
        for &item in &items {
            self.game.world.party_state.stored_items.insert(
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
        shimmer::set_object_interactive(&mut self.game, chest, true); // CCObject::SetObjectInteractive(1) 0x0069BA70, CALL at 0x00638E85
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
        if !crate::game::items::inventory::is_placeable(self.game.world, chest)
            || self
                .game
                .world
                .get(follower)
                .is_none_or(|o| o.kind != ObjectType::Creature)
        {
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
            self.game.world.party_state.stored_items.insert(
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
        // with the follower back to their slot and set, the slot's refusal not asked (g_inventoryFlags |= 0x100 at 0x00639467).
        let follower = m.pop_object()?;
        let chest = m.pop_object()?;
        if !crate::game::items::inventory::is_placeable(self.game.world, chest)
            || self
                .game
                .world
                .get(follower)
                .is_none_or(|o| o.kind != ObjectType::Creature)
        {
            return Ok(());
        }
        for item in crate::game::items::inventory::stored_in(self.game.world, chest, follower) {
            // Placed as a move is (0x00762990: the slot's test first, then out of the chest, then in): the chest's
            // removal is `CCPlaceable::OnItemRemoved` (0x0074FC60: REMOVED, the party forgets the item as
            // stored, the emptied check), which `take_item` is. The moves run with the inventory flags' 0x100 held
            // (NO_WRAPPER_CHECK: ItemLocation::CanAddChecked 0x007611A0 answers true while it is set, 0x0063942C), as
            // 346 and 347 run theirs, so an item the follower could no longer equip goes back all the same.
            if let Some(at) = self.game.world.party_state.stored_items.get(&item).copied() {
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
mod tests {
    use crate::game::items::ItemData;
    use crate::game::items::ItemTemplate;
    use crate::game::items::loot::COPPER;
    use crate::math::Vec3;
    use crate::scripting::commands::names::COUNT_ITEMS_BY_TAG;
    use crate::scripting::commands::names::GET_ITEMS_IN_INVENTORY;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Int as I, Object as O, String as S};
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// 0x006A2EB7: the tag is matched exactly, by `std::operator==`.
    #[test]
    fn count_items_by_tag_0x006a2ea0_matches_the_tag_exactly() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "Foo", "foo", c, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: 1,
            stack: 1,
            ..Default::default()
        });
        data.owner = c;
        w.get_mut(item).unwrap().item = Some(data);
        let pack = w.pack_of(c);
        w.holdings_mut(pack).unwrap().inventory.push(item);
        assert_eq!(call(&mut w, c, COUNT_ITEMS_BY_TAG, &[O(c), S("Foo".into())]), [I(1)]);
        assert_eq!(call(&mut w, c, COUNT_ITEMS_BY_TAG, &[O(c), S("foo".into())]), [I(0)]);
    }

    /// An item of `base` tagged `tag` in `holder`'s pack, its plot flag `plot`.
    fn carried(w: &mut World, holder: u32, tag: &str, base: i32, plot: bool) -> u32 {
        let item = w.add(ObjectType::Item, tag, "i", holder, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: base,
            stack: 1,
            ..Default::default()
        });
        data.owner = holder;
        data.plot = plot;
        w.get_mut(item).unwrap().item = Some(data);
        let pack = w.pack_of(holder);
        w.holdings_mut(pack).unwrap().inventory.push(item);
        item
    }

    /// An item of `base` tagged `tag` worn by `c` in `slot`.
    fn worn(w: &mut World, c: u32, slot: i32, tag: &str, base: i32) -> u32 {
        let item = w.add(ObjectType::Item, tag, "i", c, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: base,
            stack: 1,
            ..Default::default()
        });
        data.owner = c;
        w.get_mut(item).unwrap().item = Some(data);
        w.holdings_mut(c).unwrap().equipped.insert(slot, item);
        item
    }

    /// GetItemsInInventory's list for `of`, with the option, base type, tag and bIgnorePlotItems given.
    fn list(w: &mut World, of: u32, option: i32, base: i32, tag: &str, ignore_plot: i32) -> Vec<Value> {
        let got = call(
            w,
            of,
            GET_ITEMS_IN_INVENTORY,
            &[O(of), I(option), I(base), S(tag.into()), I(ignore_plot)],
        );
        let [Value::Array(_, items)] = got.as_slice() else {
            panic!("{got:?}")
        };
        items.to_vec()
    }

    /// 0x0067255C: an option of 0 or below skips the equipment (JLE); the Inventory is listed, its Backpack's items
    /// before its PlotItems' (`Inventory::CreateIterator` 0x00740530).
    #[test]
    fn get_items_in_inventory_0x00672410_option_0_lists_the_inventory_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        worn(&mut w, c, 1, "w", 1);
        let plot = carried(&mut w, c, "p", 1, true);
        let plain = carried(&mut w, c, "b", 1, false);
        assert_eq!(list(&mut w, c, 0, 0, "", 0), [O(plain), O(plot)]);
        assert_eq!(list(&mut w, c, -1, 0, "", 0), [O(plain), O(plot)]);
    }

    /// 0x0067255C then 0x00672655: an option of 1 lists the equipment, then the Inventory.
    #[test]
    fn get_items_in_inventory_0x00672410_option_1_lists_equipment_then_inventory() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let plain = carried(&mut w, c, "b", 1, false);
        let wearing = worn(&mut w, c, 1, "w", 1);
        assert_eq!(list(&mut w, c, 1, 0, "", 0), [O(wearing), O(plain)]);
    }

    /// 0x00672655: an option of 2 lists the equipment and ends before the Inventory.
    #[test]
    fn get_items_in_inventory_0x00672410_option_2_lists_equipment_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        carried(&mut w, c, "b", 1, false);
        carried(&mut w, c, "p", 1, true);
        let wearing = worn(&mut w, c, 1, "w", 1);
        assert_eq!(list(&mut w, c, 2, 0, "", 0), [O(wearing)]);
    }

    /// The Inventory's iterator (0x00740530) is the Backpack's and the PlotItems' alone: a copper item, in the Money,
    /// is not listed, with bIgnorePlotItems or without.
    #[test]
    fn get_items_in_inventory_0x00672410_never_lists_money_copper() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        carried(&mut w, c, "c", COPPER, false);
        let plain = carried(&mut w, c, "b", 1, false);
        assert_eq!(list(&mut w, c, 0, 0, "", 0), [O(plain)]);
        assert_eq!(list(&mut w, c, 0, 0, "", 1), [O(plain)]);
        assert!(list(&mut w, c, 0, COPPER, "", 0).is_empty());
    }

    /// `Inventory::FindLocationFor` (0x0073F710) tests the plot byte first: a plot copper item is a PlotItems' item, and
    /// is listed after the Backpack's without bIgnorePlotItems.
    #[test]
    fn get_items_in_inventory_0x00672410_lists_plot_copper_with_the_plot_items() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let coin = carried(&mut w, c, "c", COPPER, true);
        let plain = carried(&mut w, c, "b", 1, false);
        assert_eq!(list(&mut w, c, 0, 0, "", 0), [O(plain), O(coin)]);
        assert_eq!(list(&mut w, c, 0, 0, "", 1), [O(plain)]);
    }

    /// 0x0067266B, 0x00672676: with bIgnorePlotItems the Inventory's Backpack (+0x8) alone is walked; the equipment is
    /// listed as ever.
    #[test]
    fn get_items_in_inventory_0x00672410_ignore_plot_walks_the_backpack_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let plain = carried(&mut w, c, "b", 1, false);
        carried(&mut w, c, "p", 1, true);
        let wearing = worn(&mut w, c, 1, "w", 1);
        assert_eq!(list(&mut w, c, 1, 0, "", 1), [O(wearing), O(plain)]);
    }

    /// 0x006725B3..0x006725DC: a base type of 0 matches anything, another only an item of that base type, worn or
    /// carried.
    #[test]
    fn get_items_in_inventory_0x00672410_filters_by_base_type() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let a = carried(&mut w, c, "a", 3, false);
        let b = carried(&mut w, c, "b", 4, false);
        let wa = worn(&mut w, c, 1, "w", 3);
        let wb = worn(&mut w, c, 2, "x", 4);
        assert_eq!(list(&mut w, c, 1, 0, "", 0), [O(wa), O(wb), O(a), O(b)]);
        assert_eq!(list(&mut w, c, 1, 3, "", 0), [O(wa), O(a)]);
        assert!(list(&mut w, c, 1, 5, "", 0).is_empty());
    }

    /// 0x006725DE and `std::operator==` (0x004C0DE0): an empty tag matches anything, another only that tag, case and all.
    #[test]
    fn get_items_in_inventory_0x00672410_matches_the_tag_exactly() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let upper = carried(&mut w, c, "Bag", 1, false);
        let lower = carried(&mut w, c, "bag", 1, false);
        let wearing = worn(&mut w, c, 1, "Bag", 1);
        assert_eq!(list(&mut w, c, 1, 0, "Bag", 0), [O(wearing), O(upper)]);
        assert_eq!(list(&mut w, c, 0, 0, "bag", 0), [O(lower)]);
        assert_eq!(list(&mut w, c, 0, 0, "", 0), [O(upper), O(lower)]);
    }

    /// 0x0067283A..0x006729FF: a placeable's and a store's items are filtered by the tag alone, whatever the option,
    /// base type and bIgnorePlotItems; a plot item and copper are listed too.
    #[test]
    fn get_items_in_inventory_0x00672410_lists_a_placeable_or_store_by_tag_alone() {
        let (mut w, area) = world();
        for kind in [ObjectType::Placeable, ObjectType::Store] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            let plot = carried(&mut w, o, "t", 1, true);
            let coin = carried(&mut w, o, "t", COPPER, false);
            carried(&mut w, o, "T", 1, false);
            assert_eq!(list(&mut w, o, 2, 99, "t", 1), [O(plot), O(coin)], "{kind:?}");
            assert_eq!(list(&mut w, o, 0, 0, "", 0).len(), 3, "{kind:?}");
        }
    }

    /// 0x00672A12: an object that is no creature, placeable or store, or no object at all, gets an empty array.
    #[test]
    fn get_items_in_inventory_0x00672410_lists_nothing_for_any_other_object() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let item = carried(&mut w, c, "b", 1, false);
        let module = w.module();
        assert!(list(&mut w, area, 1, 0, "", 0).is_empty());
        assert!(list(&mut w, module, 1, 0, "", 0).is_empty());
        assert!(list(&mut w, item, 1, 0, "", 0).is_empty());
        assert!(list(&mut w, 0x7FFF_0000, 1, 0, "", 0).is_empty());
    }
}
