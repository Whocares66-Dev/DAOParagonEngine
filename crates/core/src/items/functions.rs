//! The script functions of items, by their numbers in script.ldf.

use super::{
    BITM_BASE, NO_ALERT, NO_CAN_ADD, NO_WRAPPER_CHECK, OPTION_BACKPACK, OPTION_EQUIPPED, SLOT_INVALID, active_set,
};
use crate::party::selection::StoredItem;
use crate::vm::functions::Functions;
use crate::vm::machine::Machine;
use crate::vm::value::{OBJECT_INVALID, Value};
use crate::world::ObjectType;

/// The getters of an item's own values (one object, an int back): base type, stack size, equip
/// slot, indestructible, material, value, unique, stealable, ability, material progression,
/// droppable; heraldry, irremovable, damaged, and the maximum stack size. 0 for no item.
const GETTERS: &[u16] = &[
    135, 300, 358, 378, 136, 291, 368, 641, 190, 369, 295, 171, 376, 646, 299,
];

/// The setters of an item's own values (an object and an int): material type, stack size,
/// droppable, irremovable, indestructible, damaged.
const SETTERS: &[u16] = &[137, 301, 296, 375, 377, 645, 172];

/// SetMaxInventorySize's bounds (0x007CA4F0).
const MAX_INVENTORY: i32 = 125;
/// SetItemIrremovable's command id: script command 375, handler 0x006654B0 (`ForScript_SetItemIrremovable` 0x00752BF0).
const SET_ITEM_IRREMOVABLE: u16 = 375;
/// SetItemIndestructible's command id: script command 377, handler 0x00665510 (`ForScript_SetItemIndestructible` 0x00752C30).
const SET_ITEM_INDESTRUCTIBLE: u16 = 377;

/// GetItemsInInventory's number (script.ldf).
pub(super) const ITEMS_IN_INVENTORY: u16 = 180;

impl Functions<'_> {
    pub(crate) fn item_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            // ADDITEMSUBITEM (822) and REMOVEITEMSUBITEM (823), not in script.ldf (0x00654E40, 0x00654F30): the item, then the rune (822
            // alone) and the slot; each sends the item the message its rune screen sends (AttachRuneToItem 0x00759B00, DetachRuneFromItem
            // 0x00759C60), nothing for an item that is none.
            822 | 823 => {
                let item = m.pop_object()?;
                let rune = if command == 822 {
                    m.pop_object()?
                } else {
                    OBJECT_INVALID
                };
                let slot = usize::try_from(m.pop_int()?).ok();
                if let (Some(slot), true) = (slot, self.item(item).is_some()) {
                    if command == 822 {
                        super::runes::attach_rune(self, item, rune, slot);
                    } else {
                        super::runes::detach_rune(self, item, slot);
                    }
                }
                return Ok(());
            }
            821 => {
                // GetItemSubItems (0x00670BE0, DAOLib dev/script_commands/items.md): the item's rune vector as it is,
                // an empty slot included; an empty object[] for no item.
                let item = m.pop_object()?;
                let runes = self
                    .item(item)
                    .map_or_else(Vec::new, |i| i.runes.iter().map(|&r| Value::Object(r)).collect());
                m.push(Value::Array(0x43, runes));
                return Ok(());
            }
            780 => {
                let item = m.pop_object()?;
                let vfx = m.pop_int()?;
                self.add_item_visual_effect(item, vfx);
                return Ok(());
            }
            // GetItemPropertyPower 0x00665570: handler (DAOLib dev/script_commands)
            303 | 304 | 784 | 316 => {
                return self.item_property_function(m, command);
            }
            782 | 783 => {
                let item = m.pop_object()?;
                let id = if command == 782 { Some(m.pop_int()?) } else { None };
                self.remove_item_visual_effects(item, id);
                return Ok(());
            }
            c if GETTERS.contains(&c) => {
                let item = m.pop_object()?;
                let v = if command == 299 || command == 300 {
                    // GetMaxItemStackSize, GetItemStackSize (0x0066A810, DAOLib
                    // dev/script_commands/items.md): for an item that stacks its StackSize or its
                    // stack, else 1 (runes, made ammunition); 0 for no item.
                    match self.item(item) {
                        None => 0,
                        Some(_) if !self.stacks(item) => 1,
                        Some(i) if command == 300 => i.stack,
                        Some(_) => self.max_stack(item),
                    }
                // GetItemEquipSlot 0x00665410 (the wearer's Equipment, active slots then every weapon set; 255 when not worn).
                } else if command == 358 {
                    let o = self.item(item).map(|i| i.owner);
                    o.and_then(|o| self.world.get(o))
                        .and_then(|o| o.equipped.iter().find(|(_, i)| **i == item).map(|(s, _)| *s))
                        .unwrap_or(SLOT_INVALID)
                } else {
                    self.item(item).map_or(0, |i| match command {
                        // GetBaseItemType 0x0065E2C0: handler (DAOLib dev/script_commands)
                        135 => i.base_item,
                        // IsItemIndestructible 0x0066BDE0: handler (DAOLib dev/script_commands)
                        378 => i.indestructible.into(),
                        // GetItemMaterialType 0x00669F20: handler (DAOLib dev/script_commands)
                        136 => i.material,
                        // GetItemValue: the item's Cost (+0x5A8), counted by `recalculate_cost`.
                        // GetItemValue 0x0066BD00: handler (DAOLib dev/script_commands)
                        291 => i.value,
                        368 => i.unique.into(),
                        641 => i.stealable.into(),
                        190 => i.ability,
                        // GetItemMaterialProgression 0x0066A060: handler (DAOLib dev/script_commands)
                        369 => i.material_progress,
                        295 => i.droppable.into(),
                        // GetItemHeraldry 0x0065D770: handler (DAOLib dev/script_commands)
                        171 => i.heraldry,
                        // IsItemIrremovable 0x0066BD70: handler (DAOLib dev/script_commands)
                        376 => i.irremovable.into(),
                        _ => i.damaged.into(),
                    })
                };
                m.push(Value::Int(v));
            }
            c if SETTERS.contains(&c) => {
                let item = m.pop_object()?;
                let v = m.pop_int()?;
                // SetItemMaterialType 0x00669F90.
                if command == 137 {
                    // SetItemMaterialType's handler does nothing while any rune slot is filled (0x0066A013-0x0066A048,
                    // DAOLib dev/script_commands/items.md).
                    if self
                        .item(item)
                        .is_some_and(|i| i.runes.iter().all(|r| *r == OBJECT_INVALID))
                    {
                        self.set_material(item, v);
                    }
                } else if command == 301 {
                    // SetItemStackSize (0x0066A8A0, items.md): an item that stacks alone; the size
                    // at most its StackSize and at least 0 (not 1, as script.ldf says); asked 0 or less,
                    // the item is then destroyed, out of its holder.
                    if self.stacks(item) {
                        let most = self.max_stack(item);
                        let size = v.clamp(0, most);
                        // `0066a94b CMP size,[+0x5F0] / JZ`: a size equal to the item's own sets and destroys nothing
                        // (an item at 0 asked for 0 stays); `0066a95a` then tests the clamped size, not the asked one.
                        if self.item(item).is_some_and(|i| i.stack != size) {
                            if let Some(i) = self.item_mut(item) {
                                i.stack = size;
                            }
                            if size <= 0 {
                                // `0066a96d` calls ForScript_DestroyObject 0x00752C90.
                                self.remove_and_destroy(item); // its CALL ForScript_RemoveItem at 0x00752CA7
                            }
                        }
                    }
                // SetItemHeraldry 0x0065D7D0.
                } else if command == 172 {
                    // SetItemHeraldry (DAOLib dev/script_commands/bio_appearance.md): the low byte stored (item +0x46C),
                    // then, for a wearer with an appearance, the slot of the item's own equippable-slots mask
                    // (`GetEquippableSlots` 0x00A66440, `MaskToSlot` 0x00A66490, `SlotOfInventorySlot` 0x007480D0) given the
                    // byte (`SetSlotHeraldry` 0x00747D90), and the model rebuilt (`SetAppearance` 0x006C1400).
                    let heraldry = v & 0xFF;
                    if let Some(i) = self.item_mut(item) {
                        i.heraldry = heraldry;
                    }
                    if let Some(wearer) = self.wearer(item) {
                        let mask = self.base_column(item, "EquippableSlots").unwrap_or(0) as u32;
                        let masked = crate::animation::character::mask_to_slot(mask); // call at 0x0065D854
                        let slot = crate::animation::character::slot_of_inventory_slot(i32::from(masked)); // 0x0065D85A
                        if let Some(o) = self.world.get_mut(wearer) {
                            o.creature.slot_looks.set_slot_heraldry(slot, heraldry as u8); // 0x0065D871
                        }
                        self.appearance_changed(wearer);
                    }
                } else {
                    // SetItemDamaged does nothing to an item being worn (`CCItem::SetDamaged` 0x00753250: its wearer, +0x4A8, must be -1).
                    let worn = self.wearer(item).is_some();
                    if let Some(i) = self.item_mut(item) {
                        match command {
                            296 => i.droppable = v != 0,
                            // SetItemIrremovable 0x006654B0 (ForScript_SetItemIrremovable 0x00752BF0: the attribute set, the holder told)
                            375 => i.irremovable = v != 0,
                            // SetItemIndestructible 0x00665510 (ForScript_SetItemIndestructible 0x00752C30: the attribute set, the holder told, then one more virtual call of the item's, slot 25 (0x64), which for CCItem is Stub::NoOp 0x005BDCF0)
                            377 => i.indestructible = v != 0,
                            _ if worn => {}
                            _ => i.damaged = v != 0,
                        }
                    }
                    // The holder's slot 0x28 with the item after the attribute is set: `CALL EAX` at 0x00752C1E
                    // (ForScript_SetItemIrremovable) and at 0x00752C5E (ForScript_SetItemIndestructible).
                    if matches!(command, SET_ITEM_IRREMOVABLE | SET_ITEM_INDESTRUCTIBLE) {
                        self.notify_holder(item); // CALL EAX at 0x00752C1E (irremovable), 0x00752C5E (indestructible)
                    }
                }
            }
            c if crate::store::is_store_command(c) => return self.store_function(m, command),
            404 => {
                // GetMaxInventorySize (0x0066C2A0, inventory.md): the backpack's size, the party's for a
                // pool member, for OBJECT_INVALID (the player) or a creature; -1 for anything else.
                let o = m.pop_object()?;
                let o = if o == OBJECT_INVALID { self.world.hero() } else { o };
                let creature = self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature);
                m.push(Value::Int(if creature { self.world.max_slots(o) } else { -1 }));
            }
            // SetMaxInventorySize 0x0066C340: handler (DAOLib dev/script_commands)
            405 => {
                // SetMaxInventorySize (0x007CA4F0): 1 to 125; OBJECT_INVALID the player, anything
                // not a creature nothing. Nothing is dropped when the size falls below the count.
                let size = m.pop_int()?;
                let o = m.pop_object()?;
                let o = if o == OBJECT_INVALID { self.world.hero() } else { o };
                if self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature) {
                    let pack = self.world.pack_of(o);
                    if let Some(p) = self.world.get_mut(pack) {
                        p.state.insert(crate::world::MAX_SLOTS, size.clamp(1, MAX_INVENTORY));
                    }
                }
            }
            ITEMS_IN_INVENTORY => {
                // GetItemsInInventory (COMMAND_GETITEMSININVENTORY 0x00672410): pops the object, nGetItemsOptions, the base
                // type (0 any, else the item's +0x464), the tag ("" any; compared exactly, case and all) and, when the call
                // has five arguments, bIgnorePlotItems. By the object's type: a creature lists its equipment when the
                // option is above 0 (1 all, 2 equipment only), then its Inventory unless the option is 2: with
                // bIgnorePlotItems the backpack location alone (+0x8; plot items and copper have locations of their own),
                // else the whole Inventory, which `Inventory::CreateIterator` 0x00740530 makes of the Backpack (+0x4) and the
                // PlotItems (+0x14) alone: the Money is never listed, so a copper item is left out either way (here the
                // backpack as Paragon keeps it holds the plot items too); a placeable's inventory or a store's
                // items are listed by the tag alone, whatever the option, base type and plot flag. Any other object: none.
                let o = m.pop_object()?;
                let option = m.pop_int()?;
                let base = m.pop_int()?;
                let tag = m.pop_string()?;
                let ignore_plot = m.pop_int()? != 0;
                let matches_tag = |object: &crate::world::Object| tag.is_empty() || *object.tag == *tag;
                let found: Vec<u32> = match self.world.get(o).map(|o| o.kind) {
                    Some(ObjectType::Creature) => {
                        let equipped = if option > 0 {
                            self.held(o, OPTION_EQUIPPED)
                        } else {
                            Vec::new()
                        };
                        let backpack = if option != OPTION_EQUIPPED {
                            // With bIgnorePlotItems the exe iterates the Backpack alone (the container at +8 of the Inventory's, 0x00672676),
                            // here the plot items are filtered out below. The Inventory's iterator (the Inventory attribute at 0x00672660, its iterator `Inventory::CreateIterator` 0x00740530): the Backpack's items,
                            // then the PlotItems'.
                            self.backpack_then_plot(self.held(o, OPTION_BACKPACK)) // the Inventory iterator, 0x00672666
                        } else {
                            Vec::new()
                        };
                        let wanted = |i: u32, in_backpack: bool| {
                            let Some(object) = self.world.get(i) else {
                                return false;
                            };
                            let data = object.item.as_ref();
                            (base == 0 || data.is_some_and(|d| d.base_item == base))
                                && matches_tag(object)
                                && !(in_backpack
                                    && data.is_some_and(|d| {
                                        (ignore_plot && d.plot) || d.base_item == crate::items::loot::COPPER
                                    }))
                        };
                        equipped
                            .into_iter()
                            .filter(|&i| wanted(i, false))
                            .chain(backpack.into_iter().filter(|&i| wanted(i, true)))
                            .collect()
                    }
                    Some(ObjectType::Placeable | ObjectType::Store) => self
                        .held(o, OPTION_BACKPACK)
                        .into_iter()
                        .filter(|&i| self.world.get(i).is_some_and(matches_tag))
                        .collect(),
                    _ => Vec::new(),
                };
                m.push(Value::Array(0x43, found.into_iter().map(Value::Object).collect()));
            }
            // EquipItem 0x0065CDA0: handler (DAOLib dev/script_commands)
            392 => {
                let creature = m.pop_object()?;
                let item = m.pop_object()?;
                let slot = m.pop_int()?;
                let set = m.pop_int()?;
                let done = self.equip(creature, item, slot, set);
                m.push(Value::Int(done.into()));
            }
            393 => {
                let creature = m.pop_object()?;
                let item = m.pop_object()?;
                // UnequipItem 0x0065CDA0: `CCCreature::Unequip(item)` on the creature, whatever holds the item (0x006B7690).
                let done = self.unequip(creature, item);
                m.push(Value::Int(done.into()));
            }
            212 => {
                let resref = m.stack_pop_resource()?; // StackPopResource, 0x00673690
                let target = m.pop_object()?;
                let count = m.pop_int()?;
                let tag = m.pop_string()?;
                let suppress = m.pop_int()? != 0;
                let droppable = m.pop_int()? != 0;
                // The global inventory flags 0x10, or 0x14 with bSuppressNotification, around the adds (0x00673630,
                // DAOLib dev/ITEMS.md): 0x4 keeps the party's "Items received" alert back (OnItemAdded 0x006313A0).
                let bits = if suppress { NO_CAN_ADD | NO_ALERT } else { NO_CAN_ADD };
                let first = self.with_flags(bits, |f| f.create_items(&resref, target, count, &tag, droppable));
                m.push(Value::Object(first));
            }
            340 => {
                let creature = m.pop_object()?;
                let template = m.pop_string()?;
                let replace = m.pop_int()? != 0;
                self.load_items_from_template(creature, &template, replace);
            }
            403 => {
                let item = m.pop_object()?;
                let n = m.pop_int()?;
                self.remove_item(item, n);
            }
            379 => {
                // RemoveItemsByTag (0x006660C0, inventory.md; `ForScript_RemoveItemsByTag` 0x007621E0 drops the collected
                // list: each item's slot +0x198 with 0, then the list is cleared; the matches are gathered into an `ItemMove` and destroyed by 0x007621E0 at 0x006661AF, which `remove_item` does one by one; each location's loop is `ItemLocation::RemoveByTag`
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
                let mut n = m.pop_int()?;
                // `ItemLocation::RemoveByTag` (0x00761B30): only a count of -1 means all (`local_81 = count == -1`, 0x00761B9D); any
                // other negative count takes nothing, the loop ending at once as the count is not above the 0 taken (0x00761BFD).
                let all = n == -1;
                // The tag match is exact, `std::operator==` in `ItemLocation::RemoveByTag` 0x00761B30, reached by the slot-8 call at 0x006661A1; `held_by_tag_in` ignores case.
                let exact = |f: &Self, option| {
                    let mut items = f.held_by_tag_in(o, &tag, option);
                    items.retain(|&i| f.world.get(i).is_some_and(|i| *i.tag == *tag));
                    items
                };
                // The Inventory's `RemoveByTag` (0x00740430) takes the Backpack's matches first and the PlotItems' after them (the call
                // at 0x007404BE, for all or for a count the first did not fill): an item with the plot flag is kept in PlotItems
                // (`Inventory::FindLocationFor` 0x0073F710), so the pack's plot items come last.
                let backpack = self.backpack_then_plot(exact(self, OPTION_BACKPACK)); // the slot-8 call at 0x006661A1
                let equipment = exact(self, OPTION_EQUIPPED);
                let in_backpack: i32 = backpack
                    .iter()
                    .filter(|&&i| !self.is_made(i))
                    .map(|&i| self.item(i).map_or(0, |i| i.stack))
                    .sum();
                let short = !all && in_backpack < n;
                if short {
                    let taken: Vec<u32> = backpack.iter().copied().filter(|&i| !self.is_made(i)).collect();
                    for item in taken {
                        self.take_item(item); // `ItemLocation::Remove` 0x007619E0 from `RemoveByTag`, 0x00761B30
                    }
                    n -= in_backpack;
                }
                let destroyed = if short { Vec::new() } else { backpack };
                for (item, worn) in destroyed
                    .into_iter()
                    .map(|i| (i, false))
                    .chain(equipment.into_iter().map(|i| (i, true)))
                {
                    // 0x00761BFD: `count <= taken` ends the walk (a count of 0 or any negative but -1).
                    if (n <= 0 && !all) || (worn && all) {
                        break;
                    }
                    let removed = self.remove_item(item, n);
                    if n > 0 {
                        n -= removed;
                    }
                }
            }
            380 => {
                // CountItemsByTag (0x00666210, inventory.md): a stack counts its size where the
                // item stacks, else 1; a creature's backpack and equipment. A placeable's, a store's and the party's
                // (`ItemPossessor::CountItemsByTag` 0x007630D0, `TakeItemsByTag` 0x00763070) go to its one inventory, a possessor
                // with none answering 0 and an empty move: the same walk over what it holds.
                let o = m.pop_object()?;
                let tag = m.pop_string()?;
                let count = self.held_by_tag(o, &tag).into_iter().map(|i| self.count_of(i)).sum();
                m.push(Value::Int(count));
            }
            675 => {
                // GetItemPossessedBy (0x0065CBA0, inventory.md): the first in the backpack, else in
                // the equipment.
                let o = m.pop_object()?;
                let tag = m.pop_string()?;
                // The match is exact and case-sensitive: `Backpack::FindByTag` tests `std::operator==` of the item's tag
                // (+0xB8) with the string (0x0065CC62), where `held_by_tag_in` ignores case.
                let first = self
                    .held_by_tag_in(o, &tag, OPTION_BACKPACK)
                    .into_iter()
                    .chain(self.held_by_tag_in(o, &tag, OPTION_EQUIPPED))
                    .find(|&i| self.world.get(i).is_some_and(|i| *i.tag == *tag));
                m.push(Value::Object(first.unwrap_or(OBJECT_INVALID)));
            }
            // MoveItem 0x00665EF0: handler (DAOLib dev/script_commands)
            349 => {
                // MoveItem (0x007633F0, inventory.md): the source and target must be possessors and
                // the item an item; the whole stack is taken from wherever it is, the source only
                // checked to exist.
                let from = m.pop_object()?;
                let to = m.pop_object()?;
                let item = m.pop_object()?;
                if self.possessor(from) && self.possessor(to) && self.item(item).is_some() {
                    // g_inventoryFlags (0x00C371B4) is OR'd with 0x10 (NO_CAN_ADD) around ForScript_MoveItem and restored (0x00665FCF); the move is `ForScript_MoveItem`'s call at 0x00665FE4, whose `MoveItemToSlot` is called at 0x00763462.
                    self.with_flags(NO_CAN_ADD, |f| f.move_into(item, to)); // MoveItemToSlot's call, 0x00763462
                }
            }
            // SetItemAbilityId 0x0065E330: handler (DAOLib dev/script_commands)
            191 => {
                // SetItemAbilityId (0x00752D80, items.md): the item's ability. The exe pops only the
                // item and nAbilityId, leaving nPower on the stack, as here (no shipped script calls it).
                // An equipped item's ability is not given again: the tail call, the item's vtable +0x64
                // (0x005BDCF0), is a bare ret (items.md).
                let item = m.pop_object()?;
                let ability = m.pop_int()?;
                if let Some(i) = self.item_mut(item) {
                    i.ability = ability;
                    // The holder's slot 0x28 with the item (`CALL EAX` at 0x00752DAE): a list location re-adds it.
                    self.notify_holder(item); // CALL EAX at 0x00752DAE
                }
            }
            // StorePartyInventory 0x00665CF0: handler (DAOLib dev/script_commands)
            345 => {
                // StorePartyInventory (0x00638D10, inventory.md): the party's backpack into a
                // placeable, each item noted in the party's map (+0x434) as the party's, {party, 0, 0}; plot items,
                // money and what is worn stay. The party's backpack is the one inventory. The placeable is made
                // interactive.
                let chest = m.pop_object()?;
                if !self.is_placeable(chest) {
                    return Ok(());
                }
                let party = self.world.party();
                let items: Vec<u32> = self.held(party, OPTION_BACKPACK);
                for item in items {
                    // Every item the iterator yields is noted, plot or not (0x00638DAE tests nothing); the move that follows
                    // (0x00762E90) is what leaves a plot item where it is.
                    self.world.party_state.stored_items.insert(
                        item,
                        StoredItem {
                            owner: party,
                            slot: 0,
                            weapon_set: 0,
                        },
                    );
                    if self.item(item).is_some_and(|i| !i.plot) {
                        self.with_flags(NO_WRAPPER_CHECK, |f| f.move_into(item, chest)); // StorePartyInventory's MoveAllItems call, 0x00638E52
                    }
                }
                self.set_interactive(chest);
            }
            // StoreFollowerInventory 0x00665D50: handler (DAOLib dev/script_commands)
            346 => {
                // StoreFollowerInventory (0x00638EB0, inventory.md): a follower's equipment, every
                // set's, into a placeable, each item noted with the follower, its slot and set; its
                // backpack (the party's) is left. UNEQUIP for the active set's items as they go, by the
                // Equipment remove callback (0x00797E20). The move-all (0x00762E90) gathers the items by
                // the location's iterator, the Equipment's (0x00797740, EquipmentItemIteratorImpl 0x00797510):
                // the live slots (+0x24), then set 0's and set 1's storage (+0x48, +0x68), so every set's go.
                let follower = m.pop_object()?;
                let chest = m.pop_object()?;
                if !self.is_placeable(chest) || self.world.get(follower).is_none_or(|o| o.kind != ObjectType::Creature)
                {
                    return Ok(());
                }
                let active = active_set(self.world, follower);
                let worn: Vec<(u32, i32, i32)> = self.world.get(follower).map_or(Vec::new(), |o| {
                    o.equipped
                        .iter()
                        .map(|(&s, &i)| (i, s, active))
                        .chain(o.weapon_sets.iter().map(|(&(set, s), &i)| (i, s, set)))
                        .collect()
                });
                for (item, slot, set) in worn {
                    self.world.party_state.stored_items.insert(
                        item,
                        StoredItem {
                            owner: follower,
                            slot: slot as u32,
                            weapon_set: set as u32,
                        },
                    );
                    self.with_flags(NO_WRAPPER_CHECK, |f| f.move_into(item, chest));
                }
                self.set_interactive(chest);
            }
            // RestorePartyInventory 0x00665DF0: handler (DAOLib dev/script_commands)
            347 => {
                // RestorePartyInventory (0x00639070, inventory.md): the placeable's items noted
                // as the party's back into its backpack; what the player added,
                // or a member's stored equipment, stays.
                let chest = m.pop_object()?;
                if !self.is_placeable(chest) {
                    return Ok(());
                }
                let party = self.world.party();
                for item in self.stored_in(chest, party) {
                    self.with_flags(NO_WRAPPER_CHECK, |f| f.move_into(item, party));
                }
            }
            // RestoreFollowerInventory 0x00665E50: handler (DAOLib dev/script_commands)
            348 => {
                // RestoreFollowerInventory (0x00639290, inventory.md): the placeable's items noted
                // with the follower back to their slot and set, the slot's refusal not asked (g_inventoryFlags |= 0x100 at 0x00639467).
                let follower = m.pop_object()?;
                let chest = m.pop_object()?;
                if !self.is_placeable(chest) || self.world.get(follower).is_none_or(|o| o.kind != ObjectType::Creature)
                {
                    return Ok(());
                }
                for item in self.stored_in(chest, follower) {
                    // Placed as a move is (0x00762990: the slot's test first, then out of the chest, then in): the chest's
                    // removal is `CCPlaceable::OnItemRemoved` (0x0074FC60: REMOVED, the party forgets the item as
                    // stored, the emptied check), which `take_item` is. The moves run with the inventory flags' 0x100 held
                    // (NO_WRAPPER_CHECK: ItemLocation::CanAddChecked 0x007611A0 answers true while it is set, 0x0063942C), as
                    // 346 and 347 run theirs, so an item the follower could no longer equip goes back all the same.
                    if let Some(at) = self.world.party_state.stored_items.get(&item).copied() {
                        let (slot, set) = (at.slot as i32, at.weapon_set as i32);
                        self.with_flags(NO_WRAPPER_CHECK, |f| {
                            f.take_item(item); // MoveItemTo's RemoveItem call, 0x00762AC5
                            f.equip(follower, item, slot, set);
                        });
                    }
                }
            }
            // MoveAllItems 0x00666020: handler (DAOLib dev/script_commands)
            350 => {
                // MoveAllItems (0x00763570): the source's backpack only, the list at +0xBF0 (+0x678 for a
                // placeable); what is equipped is a separate location (+0xBE0) and stays.
                let from = m.pop_object()?;
                let to = m.pop_object()?;
                if from != to {
                    for item in self.held(from, OPTION_BACKPACK) {
                        self.move_into(item, to);
                    }
                }
            }
            // GetItemStat 0x00665670 (over `ForScript_GetItemStat` 0x00753CE0, see `stat_of`).
            305 => {
                let item = m.pop_object()?;
                let stat = m.pop_int()?;
                m.push(Value::Float(self.item_stat(item, stat)));
            }
            134 => {
                // GetItemAttackRating (0x0065E230, items.md): bitm_base's CombatRating at the base
                // item's row, no material or properties; 0.0 for no item.
                let item = m.pop_object()?;
                let base = self.item(item).map(|i| i.base_item);
                let v = base.and_then(|b| self.data?.m2da_float(BITM_BASE, "CombatRating", b, ""));
                m.push(Value::Float(v.unwrap_or(0.0)));
            }
            386 => {
                let creature = m.pop_object()?;
                let level = m.pop_int()?;
                self.scale_equipped_items(creature, level);
            }
            781 => {
                // GetItemVisualEffectsIDs(oTarget) (0x00673BE0, DAOLib dev/script_commands/effect_access.md): for an item
                // (0x005D5870), the ids (+0x20) of the type-4 effects in its effect record (+0x158, the list at +4), as
                // an int[]: the ids RemoveItemVisualEffect (782) takes. Not an item: empty. Read-only. The record is the
                // object's one (read 2026-10-29 by lib-agent-2: the holder's slot 2, 0x0069A0D0, gives +0x158, and the
                // apply 0x007A1920 ends in its add 0x00A64900), so an equipped item's effect and a stored one are listed
                // alike.
                let item = m.pop_object()?;
                let ids = self
                    .world
                    .get(item)
                    .filter(|o| o.item.is_some())
                    .map(|o| {
                        o.effects
                            .iter()
                            .filter(|e| e.kind == crate::effects::TYPE_VISUAL_EFFECT)
                            .map(|e| Value::Int(e.id))
                            .collect()
                    })
                    .unwrap_or_default();
                m.push(Value::Array(0x40, ids));
            }
            // CanUseItem (0x00665710): pops the creature, then the item (items/can_use.rs).
            812 => {
                let creature = m.pop_object()?;
                let item = m.pop_object()?;
                let can = self.can_use_item(creature, item);
                m.push(Value::Int(i32::from(can)));
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

pub(crate) fn arity(command: u16) -> Option<u8> {
    if GETTERS.contains(&command) {
        return Some(1);
    }
    if SETTERS.contains(&command) {
        return Some(2);
    }
    if let Some(args) = crate::store::store_command_arity(command) {
        return Some(args);
    }
    Some(match command {
        ITEMS_IN_INVENTORY => 5,
        392 => 4,
        393 => 2,
        212 => 6,
        340 => 3,       // LoadItemsFromTemplate
        403 => 2,       // RemoveItem
        191 => 3,       // SetItemAbilityId (the script's three; the handler pops two)
        345 | 347 => 1, // StorePartyInventory, RestorePartyInventory
        346 | 348 => 2, // StoreFollowerInventory, RestoreFollowerInventory
        379 => 3,       // RemoveItemsByTag
        349 => 3,       // MoveItem
        350 => 2,       // MoveAllItems
        784 => 3,
        303 => 3, // AddItemProperty
        304 => 2, // RemoveItemProperty
        386 => 2,
        675 | 380 => 2,       // GetItemPossessedBy, CountItemsByTag
        305 | 316 => 2,       // GetItemStat, GetItemProperties
        404 => 1,             // GetMaxInventorySize
        405 => 2,             // SetMaxInventorySize
        780 | 782 => 2,       // AddItemVisualEffect, RemoveItemVisualEffect
        783 => 1,             // RemoveAllItemVisualEffects
        134 | 781 | 821 => 1, // GetItemAttackRating, GetItemVisualEffectsIDs, GetItemSubItems
        822 => 3,             // ADDITEMSUBITEM
        823 => 2,             // REMOVEITEMSUBITEM
        812 => 2,             // CanUseItem
        _ => return None,
    })
}
