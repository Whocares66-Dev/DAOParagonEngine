//! The script commands' handlers of an item's own values (its getters and setters, sub-items, visual effects, stats),
//! each a slot of the exe's `CVirtualMachineCommands` table.

use crate::animation::character;
use crate::game::effects::property_vfx;
use crate::game::items::SLOT_INVALID;
use crate::game::items::can_use;
use crate::game::items::equipment;
use crate::game::items::inventory;
use crate::game::items::stacking;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_ITEM_SUB_ITEM, GET_BASE_ITEM_TYPE, GET_ITEM_ABILITY_ID, GET_ITEM_EQUIP_SLOT, GET_ITEM_HERALDRY,
    GET_ITEM_MATERIAL_PROGRESSION, GET_ITEM_MATERIAL_TYPE, GET_ITEM_STACK_SIZE, GET_ITEM_UNIQUE, GET_ITEM_VALUE,
    GET_MAX_ITEM_STACK_SIZE, IS_ITEM_DROPPABLE, IS_ITEM_INDESTRUCTIBLE, IS_ITEM_IRREMOVABLE, IS_ITEM_STEALABLE,
    REMOVE_ITEM_VISUAL_EFFECT, SET_ITEM_DAMAGED, SET_ITEM_HERALDRY, SET_ITEM_INDESTRUCTIBLE, SET_ITEM_IRREMOVABLE,
    SET_ITEM_MATERIAL_TYPE, SET_ITEM_STACK_SIZE,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::{INTS, OBJECT_INVALID, OBJECTS, Value};
use crate::tables::bitm_base;

impl Functions<'_> {
    // ADDITEMSUBITEM (822) and REMOVEITEMSUBITEM (823), not in script.ldf (0x00654E40, 0x00654F30): the item, then the
    // rune (822 alone) and the slot; each sends the item the message its rune screen sends (AttachRuneToItem
    // 0x00759B00, DetachRuneFromItem 0x00759C60), nothing for an item that is none.
    /// The handler of `ADD_ITEM_SUB_ITEM | REMOVE_ITEM_SUB_ITEM`.
    pub(crate) fn add_item_sub_item(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let item = m.pop_object()?;
        let rune = if command == ADD_ITEM_SUB_ITEM {
            m.pop_object()?
        } else {
            OBJECT_INVALID
        };
        let slot = usize::try_from(m.pop_int()?).ok();
        if let Some(slot) = slot
            && self.game.world.item(item).is_some()
        {
            if command == ADD_ITEM_SUB_ITEM {
                crate::game::items::runes::attach_rune(&mut self.game, item, rune, slot);
            } else {
                crate::game::items::runes::detach_rune(&mut self.game, item, slot);
            }
        }
        Ok(())
    }

    pub(crate) fn get_item_sub_items(&self, m: &mut Machine) -> Result<(), String> {
        // GetItemSubItems (0x00670BE0, DAOLib dev/script_commands/items.md): the item's rune vector as it is,
        // an empty slot included; an empty object[] for no item.
        let item = m.pop_object()?;
        let runes = self
            .game
            .world
            .item(item)
            .map_or_else(Vec::new, |i| i.runes.iter().map(|&r| Value::Object(r)).collect());
        m.push(Value::array(OBJECTS, runes));
        Ok(())
    }

    pub(crate) fn add_item_visual_effect_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let item = m.pop_object()?;
        let vfx = m.pop_int()?;
        property_vfx::add_item_visual_effect(&mut self.game, item, vfx);
        Ok(())
    }

    /// The handler of `REMOVE_ITEM_VISUAL_EFFECT | REMOVE_ALL_ITEM_VISUAL_EFFECTS`.
    pub(crate) fn remove_item_visual_effect(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let item = m.pop_object()?;
        let id = if command == REMOVE_ITEM_VISUAL_EFFECT {
            Some(m.pop_int()?)
        } else {
            None
        };
        property_vfx::remove_item_visual_effects(&mut self.game, item, id);
        Ok(())
    }

    /// The handler of `c if GETTERS.contains(&c)`.
    pub(crate) fn get_base_item_type(&self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let item = Self::pop_getter_object(m, command, args)?;
        let v = if matches!(command, GET_MAX_ITEM_STACK_SIZE | GET_ITEM_STACK_SIZE) {
            // GetMaxItemStackSize, GetItemStackSize (0x0066A810, DAOLib
            // dev/script_commands/items.md): for an item that stacks its StackSize or its
            // stack, else 1 (runes, made ammunition); 0 for no item.
            match self.game.world.item(item) {
                None => 0,
                Some(_) if !stacking::stacks(self.game.world, self.game.tables, item) => 1,
                Some(i) if command == GET_ITEM_STACK_SIZE => i.stack,
                Some(_) => stacking::max_stack(self.game.world, self.game.tables, item),
            }
        // GetItemEquipSlot 0x00665410: `GetCreatureById(item->wearerId)` then `Equipment::FindItemLocation`; only
        // active-set items have a non-invalid `wearerId` (`OnItemEquipped` 0x006C16E0 runs for the active set alone,
        // `Equipment::OnItemAdded` 0x00797D10), so stowed weapon-set items and unworn items return 255.
        } else if command == GET_ITEM_EQUIP_SLOT {
            let o = self
                .game
                .world
                .item(item)
                .map(|i| i.owner)
                .filter(|&o| self.is_creature(o));
            o.and_then(|o| self.game.world.holdings(o))
                .and_then(|o| o.equipped.iter().find(|(_, i)| **i == item).map(|(s, _)| *s))
                .unwrap_or(SLOT_INVALID)
        } else {
            self.game.world.item(item).map_or(0, |i| match command {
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
                // GetItemDamaged: the whole integer (GetObjectProperty 0x00668A20, case 0x286).
                _ => i.damaged,
            })
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// The handler of `c if SETTERS.contains(&c)`.
    pub(crate) fn set_item_material_type(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let (item, v) = Self::pop_setter_arguments(m, command, args)?;
        // SetItemMaterialType 0x00669F90.
        if command == SET_ITEM_MATERIAL_TYPE {
            // SetItemMaterialType's handler does nothing while any rune slot is filled (0x0066A013-0x0066A048,
            // DAOLib dev/script_commands/items.md).
            if self
                .game
                .world
                .item(item)
                .is_some_and(|i| i.runes.iter().all(|r| *r == OBJECT_INVALID))
            {
                inventory::set_material(&mut self.game, item, v);
            }
        } else if command == SET_ITEM_STACK_SIZE {
            // SetItemStackSize (0x0066A8A0, items.md): an item that stacks alone; the size
            // at most its StackSize and at least 0 (not 1, as script.ldf says); asked 0 or less,
            // the item is then destroyed, out of its holder.
            if stacking::stacks(self.game.world, self.game.tables, item) {
                let most = stacking::max_stack(self.game.world, self.game.tables, item);
                let size = v.clamp(0, most);
                // `CMP size,[+0x5F0] / JZ` at 0x0066A94B: a size equal to the item's own sets and destroys nothing
                // (an item at 0 asked for 0 stays); 0x0066A95A then tests the clamped size, not the asked one.
                if self.game.world.item(item).is_some_and(|i| i.stack != size) {
                    if let Some(i) = self.game.world.item_mut(item) {
                        i.stack = size;
                    }
                    if size <= 0 {
                        // `0066a96d` calls the item's slot 0x198 with 0 (PUSH 0x0 at 0x0066A969):
                        // `CCItem::ForScript_DestroyObject` 0x00752C90, out of its holder now, destroyed by
                        // its event 0xB.
                        inventory::for_script_destroy_object(&mut self.game, item, 0); // CALL EDX at 0x0066A96D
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
            let holder = self.game.world.item_mut(item).map(|i| {
                i.heraldry = heraldry; // 0x0065D820
                (i.owner, i.base_item) // 0x0065D826
            });
            // GetCreatureById 0x005D58C0: a holder that is no creature (a store, a placeable) is none (JZ at
            // 0x0065D83D).
            let holder = holder.filter(|&(h, _)| self.game.world.creature(h).is_some());
            if let Some((holder, base)) = holder {
                let mask = bitm_base::equippable_slots(self.game.tables, base) as u32;
                let masked = character::mask_to_slot(mask); // call at 0x0065D854
                let slot = character::slot_of_inventory_slot(i32::from(masked)); // 0x0065D85A
                if let Some(c) = self.game.world.creature_mut(holder) {
                    c.slot_looks.set_slot_heraldry(slot, heraldry as u8); // 0x0065D871
                }
                // `SetAppearance` with the holder's own appearance: `BuildModel` (0x006BDC70) unchanged.
                equipment::build_model(&mut self.game, holder, false);
            }
        } else if command == SET_ITEM_DAMAGED {
            inventory::set_damaged(&mut self.game, item, v);
        } else {
            if let Some(i) = self.game.world.item_mut(item) {
                match command {
                    // SetItemIrremovable 0x006654B0 (ForScript_SetItemIrremovable 0x00752BF0: the attribute set, the
                    // holder told)
                    SET_ITEM_IRREMOVABLE => i.irremovable = v != 0,
                    // SetItemIndestructible 0x00665510 (ForScript_SetItemIndestructible 0x00752C30: the attribute set,
                    // the holder told, then one more virtual call of the item's, slot 25 (0x64), which for CCItem is
                    // Stub::NoOp 0x005BDCF0)
                    SET_ITEM_INDESTRUCTIBLE => i.indestructible = v != 0,
                    // SetItemDroppable.
                    _ => i.droppable = v != 0,
                }
            }
            if matches!(command, SET_ITEM_IRREMOVABLE | SET_ITEM_INDESTRUCTIBLE) {
                inventory::notify_holder(&mut self.game, item);
            }
        }
        Ok(())
    }

    // SetItemAbilityId 0x0065E330: handler (DAOLib dev/script_commands)
    pub(crate) fn set_item_ability_id(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetItemAbilityId (0x00752D80, items.md): the item's ability. The exe pops only the
        // item and nAbilityId, leaving nPower on the stack, as here (no shipped script calls it).
        // An equipped item's ability is not given again: the tail call, the item's vtable +0x64
        // (0x005BDCF0), is a bare ret (items.md).
        let item = m.pop_object()?;
        let ability = m.pop_int()?;
        if let Some(i) = self.game.world.item_mut(item) {
            i.ability = ability;
            // The holder's slot 0x28 with the item (`CALL EAX` at 0x00752DAE): a list location re-adds it.
            inventory::notify_holder(&mut self.game, item); // CALL EAX at 0x00752DAE
        }
        Ok(())
    }

    // GetItemStat 0x00665670 (over `ForScript_GetItemStat` 0x00753CE0, see `stat_of`).
    pub(crate) fn get_item_stat(&self, m: &mut Machine) -> Result<(), String> {
        let item = m.pop_object()?;
        let stat = m.pop_int()?;
        m.push(Value::Float(equipment::item_stat(
            self.game.world,
            self.game.tables,
            item,
            stat,
        )));
        Ok(())
    }

    pub(crate) fn get_item_attack_rating(&self, m: &mut Machine) -> Result<(), String> {
        // GetItemAttackRating (0x0065E230, items.md): bitm_base's CombatRating at the base
        // item's row, no material or properties; 0.0 for no item.
        let item = m.pop_object()?;
        let base = self.game.world.item(item).map(|i| i.base_item);
        let v = base.map(|b| bitm_base::combat_rating(self.game.tables, b));
        m.push(Value::Float(v.unwrap_or(0.0)));
        Ok(())
    }

    pub(crate) fn scale_equipped_items_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let level = m.pop_int()?;
        equipment::scale_equipped_items(&mut self.game, creature, level);
        Ok(())
    }

    pub(crate) fn get_item_visual_effects_ids(&self, m: &mut Machine) -> Result<(), String> {
        // GetItemVisualEffectsIDs(oTarget) (0x00673BE0, DAOLib dev/script_commands/effect_access.md): for an item
        // (0x005D5870), the ids (+0x20) of the type-4 effects in its effect record (+0x158, the list at +4), as
        // an int[]: the ids RemoveItemVisualEffect (782) takes. Not an item: empty. Read-only. The record is the
        // object's one (read 2026-10-29 by lib-agent-2: the holder's slot 2, 0x0069A0D0, gives +0x158, and the
        // apply 0x007A1920 ends in its add 0x00A64900), so an equipped item's effect and a stored one are listed
        // alike.
        let item = m.pop_object()?;
        let world = &*self.game.world;
        let ids = world.item(item).and(world.effects(item)).map_or_default(|listed| {
            // The handler walks the record itself and asks the type alone (0x00673BE0): no validity.
            listed
                .with_invalid()
                .iter()
                .filter(|e| e.kind == crate::game::effects::TYPE_VISUAL_EFFECT)
                .map(|e| Value::Int(e.id))
                .collect()
        });
        m.push(Value::array(INTS, ids));
        Ok(())
    }

    // CanUseItem (0x00665710): pops the creature, then the item (items/can_use.rs).
    pub(crate) fn can_use_item_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let creature = m.pop_object()?;
        let item = m.pop_object()?;
        let can = can_use::can_use_item(&mut self.game, creature, item);
        m.push(Value::Int(i32::from(can)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::items::{ItemData, SLOT_INVALID, SLOT_MAIN};
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_ITEM_EQUIP_SLOT;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `GetItemEquipSlot` (0x00665410) checks `GetCreatureById(item->wearerId)`: a non-creature holder returns
    /// `SLOT_INVALID` (255), a creature's active-set slot returns its slot, and a stowed weapon-set item returns 255.
    #[test]
    fn get_item_equip_slot_requires_creature_wearer_and_active_slot() {
        /// An item with its own values (an object made bare has none), held by `owner`.
        fn held(w: &mut World, area: u32, tag: &str, owner: u32) -> u32 {
            let item = w.add(ObjectType::Item, tag, tag, area, Vec3::ZERO);
            let mut data = ItemData::of(&Default::default());
            data.owner = owner;
            w.insert_part(item, data);
            item
        }
        let (mut w, area) = world();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let active_sword = held(&mut w, area, "active", hero);
        let stowed_sword = held(&mut w, area, "stowed", hero);
        let chest_sword = held(&mut w, area, "chest_sword", chest);

        w.holdings_mut(hero).unwrap().equipped.insert(SLOT_MAIN, active_sword);
        w.holdings_mut(hero)
            .unwrap()
            .weapon_sets
            .insert((1, SLOT_MAIN), stowed_sword);
        w.holdings_mut(chest).unwrap().equipped.insert(SLOT_MAIN, chest_sword);

        assert_eq!(
            call(&mut w, hero, GET_ITEM_EQUIP_SLOT, &[O(active_sword)]),
            [I(SLOT_MAIN)]
        );
        assert_eq!(
            call(&mut w, hero, GET_ITEM_EQUIP_SLOT, &[O(stowed_sword)]),
            [I(SLOT_INVALID)]
        );
        assert_eq!(
            call(&mut w, hero, GET_ITEM_EQUIP_SLOT, &[O(chest_sword)]),
            [I(SLOT_INVALID)]
        );
    }
}
