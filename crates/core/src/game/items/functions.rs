//! The script functions of items, by their numbers in script.ldf.

use super::inventory::InventoryList;
use super::{
    BITM_BASE, NO_ALERT, NO_CAN_ADD, NO_WRAPPER_CHECK, OPTION_BACKPACK, OPTION_EQUIPPED, SLOT_INVALID, active_set,
};
use crate::game::party::stored_items::StoredItem;
use crate::scripting::commands::{
    ADD_ITEM_PROPERTY, ADD_ITEM_SUB_ITEM, ADD_ITEM_VISUAL_EFFECT, CAN_USE_ITEM, COUNT_ITEMS_BY_TAG,
    CREATE_ITEM_ON_OBJECT, EQUIP_ITEM, GET_BASE_ITEM_TYPE, GET_ITEM_ABILITY_ID, GET_ITEM_ATTACK_RATING,
    GET_ITEM_DAMAGED, GET_ITEM_EQUIP_SLOT, GET_ITEM_HERALDRY, GET_ITEM_MATERIAL_PROGRESSION, GET_ITEM_MATERIAL_TYPE,
    GET_ITEM_POSSESSED_BY, GET_ITEM_PROPERTIES, GET_ITEM_PROPERTY_POWER, GET_ITEM_STACK_SIZE, GET_ITEM_STAT,
    GET_ITEM_SUB_ITEMS, GET_ITEM_UNIQUE, GET_ITEM_VALUE, GET_ITEM_VISUAL_EFFECTS_IDS, GET_ITEMS_IN_INVENTORY,
    GET_MAX_INVENTORY_SIZE, GET_MAX_ITEM_STACK_SIZE, IS_ITEM_DROPPABLE, IS_ITEM_INDESTRUCTIBLE, IS_ITEM_IRREMOVABLE,
    IS_ITEM_STEALABLE, LOAD_ITEMS_FROM_TEMPLATE, MOVE_ALL_ITEMS, MOVE_ITEM, REMOVE_ALL_ITEM_VISUAL_EFFECTS,
    REMOVE_ITEM, REMOVE_ITEM_PROPERTY, REMOVE_ITEM_SUB_ITEM, REMOVE_ITEM_VISUAL_EFFECT, REMOVE_ITEMS_BY_TAG,
    RESTORE_FOLLOWER_INVENTORY, RESTORE_PARTY_INVENTORY, SCALE_EQUIPPED_ITEMS, SET_ITEM_ABILITY_ID, SET_ITEM_DAMAGED,
    SET_ITEM_DROPPABLE, SET_ITEM_HERALDRY, SET_ITEM_INDESTRUCTIBLE, SET_ITEM_IRREMOVABLE, SET_ITEM_MATERIAL_TYPE,
    SET_ITEM_STACK_SIZE, SET_MAX_INVENTORY_SIZE, STORE_FOLLOWER_INVENTORY, STORE_PARTY_INVENTORY, UNEQUIP_ITEM,
};
use crate::scripting::functions::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

/// The getters of an item's own values (one object, an int back): base type, stack size, equip
/// slot, indestructible, material, value, unique, stealable, ability, material progression,
/// droppable; heraldry, irremovable, damaged, and the maximum stack size. 0 for no item.
const GETTERS: &[u16] = &[
    GET_BASE_ITEM_TYPE,
    GET_ITEM_STACK_SIZE,
    GET_ITEM_EQUIP_SLOT,
    IS_ITEM_INDESTRUCTIBLE,
    GET_ITEM_MATERIAL_TYPE,
    GET_ITEM_VALUE,
    GET_ITEM_UNIQUE,
    IS_ITEM_STEALABLE,
    GET_ITEM_ABILITY_ID,
    GET_ITEM_MATERIAL_PROGRESSION,
    IS_ITEM_DROPPABLE,
    GET_ITEM_HERALDRY,
    IS_ITEM_IRREMOVABLE,
    GET_ITEM_DAMAGED,
    GET_MAX_ITEM_STACK_SIZE,
];

/// The setters of an item's own values (an object and an int): material type, stack size,
/// droppable, irremovable, indestructible, damaged.
const SETTERS: &[u16] = &[
    SET_ITEM_MATERIAL_TYPE,
    SET_ITEM_STACK_SIZE,
    SET_ITEM_DROPPABLE,
    SET_ITEM_IRREMOVABLE,
    SET_ITEM_INDESTRUCTIBLE,
    SET_ITEM_DAMAGED,
    SET_ITEM_HERALDRY,
];

/// SetMaxInventorySize's most slots, `CMP ECX,0x7D` at 0x0066C3A0 (the least is 1, 0x0066C3AA).
const MAX_INVENTORY: i32 = 125;

impl Functions<'_> {
    pub(crate) fn item_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            // ADDITEMSUBITEM (822) and REMOVEITEMSUBITEM (823), not in script.ldf (0x00654E40, 0x00654F30): the item, then the rune (822
            // alone) and the slot; each sends the item the message its rune screen sends (AttachRuneToItem 0x00759B00, DetachRuneFromItem
            // 0x00759C60), nothing for an item that is none.
            ADD_ITEM_SUB_ITEM | REMOVE_ITEM_SUB_ITEM => {
                let item = m.pop_object()?;
                let rune = if command == ADD_ITEM_SUB_ITEM {
                    m.pop_object()?
                } else {
                    OBJECT_INVALID
                };
                let slot = usize::try_from(m.pop_int()?).ok();
                if let (Some(slot), true) = (slot, self.item(item).is_some()) {
                    if command == ADD_ITEM_SUB_ITEM {
                        super::runes::attach_rune(self, item, rune, slot);
                    } else {
                        super::runes::detach_rune(self, item, slot);
                    }
                }
                return Ok(());
            }
            GET_ITEM_SUB_ITEMS => {
                // GetItemSubItems (0x00670BE0, DAOLib dev/script_commands/items.md): the item's rune vector as it is,
                // an empty slot included; an empty object[] for no item.
                let item = m.pop_object()?;
                let runes = self
                    .item(item)
                    .map_or_else(Vec::new, |i| i.runes.iter().map(|&r| Value::Object(r)).collect());
                m.push(Value::array(0x43, runes));
                return Ok(());
            }
            ADD_ITEM_VISUAL_EFFECT => {
                let item = m.pop_object()?;
                let vfx = m.pop_int()?;
                self.add_item_visual_effect(item, vfx);
                return Ok(());
            }
            // GetItemPropertyPower 0x00665570: handler (DAOLib dev/script_commands)
            ADD_ITEM_PROPERTY | REMOVE_ITEM_PROPERTY | GET_ITEM_PROPERTY_POWER | GET_ITEM_PROPERTIES => {
                return self.item_property_function(m, command);
            }
            REMOVE_ITEM_VISUAL_EFFECT | REMOVE_ALL_ITEM_VISUAL_EFFECTS => {
                let item = m.pop_object()?;
                let id = if command == REMOVE_ITEM_VISUAL_EFFECT {
                    Some(m.pop_int()?)
                } else {
                    None
                };
                self.remove_item_visual_effects(item, id);
                return Ok(());
            }
            c if GETTERS.contains(&c) => {
                let item = m.pop_object()?;
                let v = if command == GET_MAX_ITEM_STACK_SIZE || command == GET_ITEM_STACK_SIZE {
                    // GetMaxItemStackSize, GetItemStackSize (0x0066A810, DAOLib
                    // dev/script_commands/items.md): for an item that stacks its StackSize or its
                    // stack, else 1 (runes, made ammunition); 0 for no item.
                    match self.item(item) {
                        None => 0,
                        Some(_) if !self.stacks(item) => 1,
                        Some(i) if command == GET_ITEM_STACK_SIZE => i.stack,
                        Some(_) => self.max_stack(item),
                    }
                // GetItemEquipSlot 0x00665410 (the wearer's Equipment, active slots then every weapon set; 255 when not worn).
                } else if command == GET_ITEM_EQUIP_SLOT {
                    let o = self.item(item).map(|i| i.owner);
                    o.and_then(|o| self.world.get(o))
                        .and_then(|o| o.equipped.iter().find(|(_, i)| **i == item).map(|(s, _)| *s))
                        .unwrap_or(SLOT_INVALID)
                } else {
                    self.item(item).map_or(0, |i| match command {
                        // GetBaseItemType 0x0065E2C0: handler (DAOLib dev/script_commands)
                        GET_BASE_ITEM_TYPE => i.base_item,
                        // IsItemIndestructible 0x0066BDE0: handler (DAOLib dev/script_commands)
                        IS_ITEM_INDESTRUCTIBLE => i.indestructible.into(),
                        // GetItemMaterialType 0x00669F20: handler (DAOLib dev/script_commands)
                        GET_ITEM_MATERIAL_TYPE => i.material,
                        // GetItemValue: the item's Cost (+0x5A8), counted by `recalculate_cost`.
                        // GetItemValue 0x0066BD00: handler (DAOLib dev/script_commands)
                        GET_ITEM_VALUE => i.value,
                        GET_ITEM_UNIQUE => i.unique.into(),
                        IS_ITEM_STEALABLE => i.stealable.into(),
                        GET_ITEM_ABILITY_ID => i.ability,
                        // GetItemMaterialProgression 0x0066A060: handler (DAOLib dev/script_commands)
                        GET_ITEM_MATERIAL_PROGRESSION => i.material_progress,
                        IS_ITEM_DROPPABLE => i.droppable.into(),
                        // GetItemHeraldry 0x0065D770: handler (DAOLib dev/script_commands)
                        GET_ITEM_HERALDRY => i.heraldry,
                        // IsItemIrremovable 0x0066BD70: handler (DAOLib dev/script_commands)
                        IS_ITEM_IRREMOVABLE => i.irremovable.into(),
                        _ => i.damaged.into(),
                    })
                };
                m.push(Value::Int(v));
            }
            c if SETTERS.contains(&c) => {
                let item = m.pop_object()?;
                let v = m.pop_int()?;
                // SetItemMaterialType 0x00669F90.
                if command == SET_ITEM_MATERIAL_TYPE {
                    // SetItemMaterialType's handler does nothing while any rune slot is filled (0x0066A013-0x0066A048,
                    // DAOLib dev/script_commands/items.md).
                    if self
                        .item(item)
                        .is_some_and(|i| i.runes.iter().all(|r| *r == OBJECT_INVALID))
                    {
                        self.set_material(item, v);
                    }
                } else if command == SET_ITEM_STACK_SIZE {
                    // SetItemStackSize (0x0066A8A0, items.md): an item that stacks alone; the size
                    // at most its StackSize and at least 0 (not 1, as script.ldf says); asked 0 or less,
                    // the item is then destroyed, out of its holder.
                    if self.stacks(item) {
                        let most = self.max_stack(item);
                        let size = v.clamp(0, most);
                        // `CMP size,[+0x5F0] / JZ` at 0x0066A94B: a size equal to the item's own sets and destroys nothing
                        // (an item at 0 asked for 0 stays); 0x0066A95A then tests the clamped size, not the asked one.
                        if self.item(item).is_some_and(|i| i.stack != size) {
                            if let Some(i) = self.item_mut(item) {
                                i.stack = size;
                            }
                            if size <= 0 {
                                // `0066a96d` calls the item's slot 0x198 with 0 (PUSH 0x0 at 0x0066A969):
                                // `CCItem::ForScript_DestroyObject` 0x00752C90, out of its holder now, destroyed by
                                // its event 0xB.
                                let now = self.world.now;
                                self.for_script_destroy_object(item, 0, now); // CALL EDX at 0x0066A96D
                            }
                        }
                    }
                // SetItemHeraldry 0x0065D7D0.
                } else if command == SET_ITEM_HERALDRY {
                    // SetItemHeraldry (DAOLib dev/script_commands/bio_appearance.md): the low byte stored (item +0x46C),
                    // then, for a holder with an appearance, the slot of the item's own equippable-slots mask
                    // (`GetEquippableSlots` 0x00A66440, `MaskToSlot` 0x00A66490, `SlotOfInventorySlot` 0x007480D0) given the
                    // byte (`SetSlotHeraldry` 0x00747D90), and the model rebuilt (`SetAppearance` 0x006C1400). The creature is
                    // the item's holder (+0x448, `GetCreatureById` at 0x0065D834), not its wearer (+0x4A8): an item held in the
                    // backpack writes its slot's heraldry too.
                    let heraldry = v & 0xFF;
                    let holder = self.item_mut(item).map(|i| {
                        i.heraldry = heraldry; // 0x0065D820
                        i.owner // 0x0065D826
                    });
                    // GetCreatureById 0x005D58C0: a holder that is no creature (a store, a placeable) is none (JZ at 0x0065D83D).
                    let holder = holder.filter(|&h| self.world.get(h).is_some_and(|o| o.kind == ObjectType::Creature));
                    if let Some(holder) = holder {
                        let mask = self.base_column(item, "EquippableSlots").unwrap_or(0) as u32;
                        let masked = crate::animation::character::mask_to_slot(mask); // call at 0x0065D854
                        let slot = crate::animation::character::slot_of_inventory_slot(i32::from(masked)); // 0x0065D85A
                        if let Some(o) = self.world.get_mut(holder) {
                            o.creature.slot_looks.set_slot_heraldry(slot, heraldry as u8); // 0x0065D871
                        }
                        // `SetAppearance` with the holder's own appearance: `BuildModel` (0x006BDC70) unchanged.
                        crate::game::items::equipment::build_model(self, holder, false);
                    }
                } else {
                    // SetItemDamaged does nothing to an item being worn (`CCItem::SetDamaged` 0x00753250: its wearer, +0x4A8, must be -1).
                    let worn = self.wearer(item).is_some();
                    if let Some(i) = self.item_mut(item) {
                        match command {
                            SET_ITEM_DROPPABLE => i.droppable = v != 0,
                            // SetItemIrremovable 0x006654B0 (ForScript_SetItemIrremovable 0x00752BF0: the attribute set, the holder told)
                            SET_ITEM_IRREMOVABLE => i.irremovable = v != 0,
                            // SetItemIndestructible 0x00665510 (ForScript_SetItemIndestructible 0x00752C30: the attribute set, the holder told, then one more virtual call of the item's, slot 25 (0x64), which for CCItem is Stub::NoOp 0x005BDCF0)
                            SET_ITEM_INDESTRUCTIBLE => i.indestructible = v != 0,
                            _ if worn => {}
                            _ => i.damaged = v != 0,
                        }
                    }
                    // The holder's slot 0x28 with the item after the attribute is set: `CALL EAX` at 0x00752C1E
                    // (ForScript_SetItemIrremovable) and at 0x00752C5E (ForScript_SetItemIndestructible), and in
                    // `CCItem::SetDamaged`'s branch for an item not worn (0x00753250: the holder +0x4E8's slot 0x28).
                    if matches!(command, SET_ITEM_IRREMOVABLE | SET_ITEM_INDESTRUCTIBLE)
                        || (command == SET_ITEM_DAMAGED && !worn)
                    {
                        self.notify_holder(item); // CALL EAX at 0x00752C1E (irremovable), 0x00752C5E (indestructible)
                    }
                }
            }
            c if crate::game::store::is_store_command(c) => return self.store_function(m, command),
            GET_MAX_INVENTORY_SIZE => {
                // GetMaxInventorySize (0x0066C2A0, inventory.md): the backpack's size (the Inventory +0xBF0's Backpack +0x8,
                // its +0x28), the party's for a pool member, for a creature; -1 for anything else. OBJECT_INVALID is the
                // controlled creature (`GetControlledCreatureId` 0x005D5CA0 at 0x0066C2D5), not the hero: with none
                // controlled the -1 it answers is no creature, and the command -1.
                let o = m.pop_object()?;
                let o = if o == OBJECT_INVALID {
                    crate::game::party::selection::controlled(self.world)
                } else {
                    o
                };
                let creature = self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature);
                m.push(Value::Int(if creature { self.world.max_slots(o) } else { -1 }));
            }
            // SetMaxInventorySize 0x0066C340: handler (DAOLib dev/script_commands)
            SET_MAX_INVENTORY_SIZE => {
                // SetMaxInventorySize (0x0066C340, the set `ListItemLocation::SetMaxInventorySize` 0x007CA4F0 at 0x0066C3E2):
                // the size popped first, then the object; clamped to 1..125; the creature's backpack (Inventory +0xBF0,
                // Backpack +0x8), the party's for a pool member; anything not a creature nothing. OBJECT_INVALID is the
                // controlled creature (`GetControlledCreatureId` 0x005D5CA0 at 0x0066C394), not the hero: with none
                // controlled nothing is set. Nothing is dropped when the size falls below the count.
                let size = m.pop_int()?;
                let o = m.pop_object()?;
                let o = if o == OBJECT_INVALID {
                    crate::game::party::selection::controlled(self.world)
                } else {
                    o
                };
                if self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature) {
                    let pack = self.world.pack_of(o);
                    if let Some(p) = self.world.get_mut(pack) {
                        p.state.insert(
                            crate::game::items::list_item_location::MAX_SLOTS,
                            size.clamp(1, MAX_INVENTORY),
                        );
                    }
                }
            }
            GET_ITEMS_IN_INVENTORY => {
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
                let ignore_plot = m.pop_int()? != 0;
                let matches_tag = |object: &crate::world::state::object::Object| tag.is_empty() || *object.tag == *tag;
                let found: Vec<u32> = match self.world.get(o).map(|o| o.kind) {
                    Some(ObjectType::Creature) => {
                        let equipped = if option > 0 {
                            self.held(o, OPTION_EQUIPPED)
                        } else {
                            Vec::new()
                        };
                        let backpack = if option != OPTION_EQUIPPED {
                            // The Inventory attribute (+0xBF0, 0x00672660). Without bIgnorePlotItems its iterator
                            // (`Inventory::CreateIterator` 0x00740530): the Backpack's items, then the PlotItems', no Money.
                            let mut listed = self.location_items(o);
                            if ignore_plot {
                                // The Inventory's Backpack (+0x8) alone, iterated by itself (0x00672676).
                                listed.retain(|&i| {
                                    self.item(i)
                                        .is_none_or(|d| InventoryList::of(d) == InventoryList::Backpack)
                                });
                            }
                            listed
                        } else {
                            Vec::new()
                        };
                        // Each item: the base type (the item's +0x464 as a word, 0x006725D1) when one is asked, then the tag.
                        let wanted = |i: u32| {
                            let Some(object) = self.world.get(i) else {
                                return false;
                            };
                            let data = object.item.as_ref();
                            (base == 0 || data.is_some_and(|d| d.base_item == base)) && matches_tag(object)
                        };
                        equipped.into_iter().chain(backpack).filter(|&i| wanted(i)).collect()
                    }
                    Some(ObjectType::Placeable | ObjectType::Store) => self
                        .held(o, OPTION_BACKPACK)
                        .into_iter()
                        .filter(|&i| self.world.get(i).is_some_and(matches_tag))
                        .collect(),
                    _ => Vec::new(),
                };
                m.push(Value::array(0x43, found.into_iter().map(Value::Object).collect()));
            }
            // EquipItem 0x0065CDA0: handler (DAOLib dev/script_commands)
            EQUIP_ITEM => {
                let creature = m.pop_object()?;
                let item = m.pop_object()?;
                let slot = m.pop_int()?;
                let set = m.pop_int()?;
                let done = self.equip(creature, item, slot, set);
                m.push(Value::Int(done.into()));
            }
            UNEQUIP_ITEM => {
                let creature = m.pop_object()?;
                let item = m.pop_object()?;
                // UnequipItem 0x0065CDA0: `CCCreature::Unequip(item)` on the creature, whatever holds the item (0x006B7690).
                let done = self.unequip(creature, item);
                m.push(Value::Int(done.into()));
            }
            CREATE_ITEM_ON_OBJECT => {
                let resref = m.stack_pop_resource()?; // StackPopResource, 0x00673690
                let target = m.pop_object()?;
                let count = m.pop_int()?;
                let tag = m.pop_string()?;
                let suppress = m.pop_int()? != 0;
                let droppable = m.pop_int()? != 0;
                // The global inventory flags 0x10, or 0x14 with bSuppressNotification, around the adds (0x00673630,
                // DAOLib dev/ITEMS.md): 0x4 keeps the party's "Items received" alert back (OnItemAdded 0x006313A0).
                let bits = if suppress { NO_CAN_ADD | NO_ALERT } else { NO_CAN_ADD };
                // The made list's back (`VectorBackOrDefault` 0x0066DF50 at 0x0067385E), or OBJECT_INVALID (EBX, 0x00673767).
                let last = self.with_flags(bits, |f| f.create_items(&resref, target, count, &tag, droppable));
                m.push(Value::Object(last)); // StackPushObject, 0x006738B9
            }
            LOAD_ITEMS_FROM_TEMPLATE => {
                let creature = m.pop_object()?;
                let template = m.pop_string()?;
                let replace = m.pop_int()? != 0;
                self.load_items_from_template(creature, &template, replace);
            }
            REMOVE_ITEM => {
                let item = m.pop_object()?;
                let n = m.pop_int()?;
                self.remove_item(item, n);
            }
            REMOVE_ITEMS_BY_TAG => {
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
                // `Inventory::RemoveByTag` (0x00740430), a creature's or the party's: the Backpack's (+0x8) `RemoveByTag` first
                // (0x007404A1); the PlotItems' (+0x18) only where that one fell short or for all (0x007404A3..0x007404BE), asked
                // the whole count again (EBX at 0x007404CF), its items appended to the move (0x007404ED) but not its count: the
                // move's +0x34 the creature compares with `n` is the Backpack's alone. The Money (+0x28, copper) is never walked.
                // A placeable's or a store's one list is all Backpack here.
                let inventory = self.world.is_inventory(o);
                let list_of = |f: &Self, i: u32| {
                    let kind = f.item(i).map(InventoryList::of);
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
                    .filter(|&&i| !self.is_made(i))
                    .map(|&i| self.item(i).map_or(0, |i| i.stack))
                    .sum();
                let short = !all && in_backpack < n;
                // The move the command is handed and destroys (0x007621E0 at 0x006661AF), its items taken from their
                // holders by `ItemLocation::Remove` 0x007619E0 as they are gathered.
                let mut moved: Vec<u32> = Vec::new();
                if short {
                    // A creature drops the Inventory's move for its equipment's (0x006B350F): what the Inventory took is
                    // out of the pack and destroyed by no one. The party, a placeable and a store hand the move on as it
                    // is (`ItemPossessor::TakeItemsByTag` 0x00763070), and the command destroys every item in it.
                    let dropped = self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature);
                    let mut out = |f: &mut Self, item: u32| {
                        f.take_item(item); // `ItemLocation::Remove` 0x007619E0 from `RemoveByTag`, 0x00761B30
                        if !dropped {
                            moved.push(item);
                        }
                    };
                    let taken: Vec<u32> = backpack.iter().copied().filter(|&i| !self.is_made(i)).collect();
                    for item in taken {
                        out(self, item);
                    }
                    // The PlotItems' pass (0x007404D8) with the count as given, its items appended to the same move.
                    let mut left = n;
                    for &item in &plot {
                        if left <= 0 {
                            break; // 0x00761BFD
                        }
                        let Some((stack, infinite)) = self.item(item).map(|i| (i.stack, i.props.infinite)) else {
                            continue;
                        };
                        // `ItemLocation::Remove` 0x007619E0: an infinite item counts as 0x7FFFFFFF (0x00761A88); a count
                        // below the stack splits that many off (0x00761AAE), else the whole item is taken.
                        let have = if infinite { i32::MAX } else { stack };
                        if left < have {
                            if let Some(copy) = self.split_off(item, left) {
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
                    let Some((taken, removed)) = self.take_count(item, n) else {
                        continue;
                    };
                    moved.extend(taken);
                    if n > 0 {
                        n -= removed;
                    }
                }
                self.for_script_remove_items_by_tag(moved); // 0x007621E0, CALL at 0x006661AF
            }
            COUNT_ITEMS_BY_TAG => {
                // CountItemsByTag (0x00666210, inventory.md): a stack counts its size where the
                // item stacks, else 1; a creature's backpack and equipment. A placeable's, a store's and the party's
                // (`ItemPossessor::CountItemsByTag` 0x007630D0, `TakeItemsByTag` 0x00763070) go to its one inventory, a possessor
                // with none answering 0 and an empty move: the same walk over what it holds.
                let o = m.pop_object()?;
                let tag = m.pop_string()?;
                let count = self.held_by_tag(o, &tag).into_iter().map(|i| self.count_of(i)).sum();
                m.push(Value::Int(count));
            }
            GET_ITEM_POSSESSED_BY => {
                // GetItemPossessedBy (0x0065CBA0, inventory.md): the first in the backpack, else in
                // the equipment.
                let o = m.pop_object()?;
                let tag = m.pop_string()?;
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
                let backpack = self.held_by_tag_in(o, &tag, OPTION_BACKPACK);
                let backpack = if self.world.is_inventory(o) {
                    let mut listed = self.backpack_then_plot(backpack);
                    listed.retain(|&i| {
                        self.item(i)
                            .is_none_or(|i| InventoryList::of(i) != InventoryList::Money)
                    });
                    listed
                } else {
                    backpack
                };
                let first = backpack
                    .into_iter()
                    .chain(self.held_by_tag_in(o, &tag, OPTION_EQUIPPED))
                    .find(|&i| self.world.get(i).is_some_and(|i| *i.tag == *tag));
                m.push(Value::Object(first.unwrap_or(OBJECT_INVALID)));
            }
            // MoveItem 0x00665EF0: handler (DAOLib dev/script_commands)
            MOVE_ITEM => {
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
            SET_ITEM_ABILITY_ID => {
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
            STORE_PARTY_INVENTORY => {
                // StorePartyInventory (0x00638D10, inventory.md): the party's Backpack list into a placeable, each item
                // noted in the party's map (+0x434) as the party's, {party, 0, 0}; then the placeable made interactive.
                // The location walked and moved is the party Inventory's (+0x20C) Backpack at +0x8 (0x00638D4E..0x00638D5C),
                // not the whole Inventory: its PlotItems (+0x18) and Money (+0x28) are neither walked nor moved, so a plot
                // item and copper stay, unnoted; what is worn is a separate location and stays too.
                let chest = m.pop_object()?;
                if !self.is_placeable(chest) {
                    return Ok(());
                }
                let party = self.world.party();
                let mut items: Vec<u32> = self.held(party, OPTION_BACKPACK);
                items.retain(|&i| {
                    self.item(i)
                        .is_some_and(|d| InventoryList::of(d) == InventoryList::Backpack)
                });
                // Every item the Backpack's iterator yields is noted first (0x00638D86..0x00638E0E), all before any moves.
                for &item in &items {
                    self.world.party_state.stored_items.insert(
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
                self.with_flags(NO_WRAPPER_CHECK, |f| {
                    for item in items {
                        f.move_into(item, chest);
                    }
                });
                self.set_object_interactive(chest, true); // CCObject::SetObjectInteractive(1) 0x0069BA70, CALL at 0x00638E85
            }
            // StoreFollowerInventory 0x00665D50: handler (DAOLib dev/script_commands)
            STORE_FOLLOWER_INVENTORY => {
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
                self.set_object_interactive(chest, true); // CCObject::SetObjectInteractive(1) 0x0069BA70
            }
            // RestorePartyInventory 0x00665DF0: handler (DAOLib dev/script_commands)
            RESTORE_PARTY_INVENTORY => {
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
            RESTORE_FOLLOWER_INVENTORY => {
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
            MOVE_ALL_ITEMS => {
                // `ScriptBackend::ForScript_MoveAllItems` (0x00763570), called on the target's possessor with the source's
                // id: the source's item location (slot +0x18, CALL at 0x007635CF) moved into the target's (0x007635DF) by
                // `ItemLocation::MoveAllItems` (0x00762E90 at 0x00763608): the Inventory's Backpack and PlotItems for a
                // creature or the party, never its copper; what is equipped is a separate location and stays.
                let from = m.pop_object()?;
                let to = m.pop_object()?;
                // The handler (0x00666020) moves nothing unless both are item possessors (GetItemPossessorById 0x005D5C20,
                // the JZs at 0x0066608A and 0x0066608E): an area or an item, as source or target, is left as it is.
                if from != to && self.possessor(from) && self.possessor(to) {
                    for item in self.location_items(from) {
                        self.move_into(item, to);
                    }
                }
            }
            // GetItemStat 0x00665670 (over `ForScript_GetItemStat` 0x00753CE0, see `stat_of`).
            GET_ITEM_STAT => {
                let item = m.pop_object()?;
                let stat = m.pop_int()?;
                m.push(Value::Float(self.item_stat(item, stat)));
            }
            GET_ITEM_ATTACK_RATING => {
                // GetItemAttackRating (0x0065E230, items.md): bitm_base's CombatRating at the base
                // item's row, no material or properties; 0.0 for no item.
                let item = m.pop_object()?;
                let base = self.item(item).map(|i| i.base_item);
                let v = base.and_then(|b| self.data?.m2da_float(BITM_BASE, "CombatRating", b, ""));
                m.push(Value::Float(v.unwrap_or(0.0)));
            }
            SCALE_EQUIPPED_ITEMS => {
                let creature = m.pop_object()?;
                let level = m.pop_int()?;
                self.scale_equipped_items(creature, level);
            }
            GET_ITEM_VISUAL_EFFECTS_IDS => {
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
                        // The handler walks the record itself and asks the type alone (0x00673BE0): no validity.
                        o.effects
                            .with_invalid()
                            .iter()
                            .filter(|e| e.kind == crate::game::effects::TYPE_VISUAL_EFFECT)
                            .map(|e| Value::Int(e.id))
                            .collect()
                    })
                    .unwrap_or_default();
                m.push(Value::array(0x40, ids));
            }
            // CanUseItem (0x00665710): pops the creature, then the item (items/can_use.rs).
            CAN_USE_ITEM => {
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
    if let Some(args) = crate::game::store::store_command_arity(command) {
        return Some(args);
    }
    Some(match command {
        GET_ITEMS_IN_INVENTORY => 5,
        EQUIP_ITEM => 4,
        UNEQUIP_ITEM => 2,
        CREATE_ITEM_ON_OBJECT => 6,
        LOAD_ITEMS_FROM_TEMPLATE => 3,                        // LoadItemsFromTemplate
        REMOVE_ITEM => 2,                                     // RemoveItem
        SET_ITEM_ABILITY_ID => 3, // SetItemAbilityId (the script's three; the handler pops two)
        STORE_PARTY_INVENTORY | RESTORE_PARTY_INVENTORY => 1, // StorePartyInventory, RestorePartyInventory
        STORE_FOLLOWER_INVENTORY | RESTORE_FOLLOWER_INVENTORY => 2, // StoreFollowerInventory, RestoreFollowerInventory
        REMOVE_ITEMS_BY_TAG => 3, // RemoveItemsByTag
        MOVE_ITEM => 3,           // MoveItem
        MOVE_ALL_ITEMS => 2,      // MoveAllItems
        GET_ITEM_PROPERTY_POWER => 3,
        ADD_ITEM_PROPERTY => 3,    // AddItemProperty
        REMOVE_ITEM_PROPERTY => 2, // RemoveItemProperty
        SCALE_EQUIPPED_ITEMS => 2,
        GET_ITEM_POSSESSED_BY | COUNT_ITEMS_BY_TAG => 2, // GetItemPossessedBy, CountItemsByTag
        GET_ITEM_STAT | GET_ITEM_PROPERTIES => 2,        // GetItemStat, GetItemProperties
        GET_MAX_INVENTORY_SIZE => 1,                     // GetMaxInventorySize
        SET_MAX_INVENTORY_SIZE => 2,                     // SetMaxInventorySize
        ADD_ITEM_VISUAL_EFFECT | REMOVE_ITEM_VISUAL_EFFECT => 2, // AddItemVisualEffect, RemoveItemVisualEffect
        REMOVE_ALL_ITEM_VISUAL_EFFECTS => 1,             // RemoveAllItemVisualEffects
        GET_ITEM_ATTACK_RATING | GET_ITEM_VISUAL_EFFECTS_IDS | GET_ITEM_SUB_ITEMS => 1, // GetItemAttackRating, GetItemVisualEffectsIDs, GetItemSubItems
        ADD_ITEM_SUB_ITEM => 3,                                                         // ADDITEMSUBITEM
        REMOVE_ITEM_SUB_ITEM => 2,                                                      // REMOVEITEMSUBITEM
        CAN_USE_ITEM => 2,                                                              // CanUseItem
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::game::items::ItemData;
    use crate::game::items::ItemTemplate;
    use crate::math::Vec3;
    use crate::scripting::commands::COUNT_ITEMS_BY_TAG;
    use crate::scripting::value::Value::{Int as I, Object as O, String as S};
    use crate::test_support::{call, creature, world};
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
        w.get_mut(pack).unwrap().inventory.push(item);
        assert_eq!(call(&mut w, c, COUNT_ITEMS_BY_TAG, &[O(c), S("Foo".into())]), [I(1)]);
        assert_eq!(call(&mut w, c, COUNT_ITEMS_BY_TAG, &[O(c), S("foo".into())]), [I(0)]);
    }

    use crate::game::items::loot::COPPER;
    use crate::scripting::commands::GET_ITEMS_IN_INVENTORY;
    use crate::{scripting::value::Value, world::World};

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
        w.get_mut(pack).unwrap().inventory.push(item);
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
        w.get_mut(c).unwrap().equipped.insert(slot, item);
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
