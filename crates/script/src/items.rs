//! Script functions of items (dev/plan.md, workstream 3). Items are not objects of the world yet
//! (a creature's inventory and equipment are not given to it), so every item a script asks of
//! is no item: its properties read 0, an inventory is empty, equipping fails and nothing is made;
//! a setter on an item, and a move or removal of items, does nothing.

use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{OBJECT_INVALID, Value};
use crate::world::ObjectType;

/// The getters of an item's own values (one object, an int back): base type, stack size, equip
/// slot, indestructible, material, value, unique, stealable, ability, material progression,
/// droppable; heraldry, irremovable, damaged, and the maximum stack size (0 for no item, its doc
/// comment).
const GETTERS: &[u16] = &[
    135, 300, 358, 378, 136, 291, 368, 641, 190, 369, 295, 171, 376, 646, 299,
];

/// Functions that take their arguments and do nothing while there are no items, by number and
/// argument count.
const NOTHING_YET: &[(u16, u8)] = &[
    (137, 2), // SetItemMaterialType
    (379, 3), // RemoveItemsByTag
    (349, 3), // MoveItem
    (350, 2), // MoveAllItems
    (377, 2), // SetItemIndestructible
    (296, 2), // SetItemDroppable
    (303, 3), // AddItemProperty
    (304, 2), // RemoveItemProperty
    (403, 2), // RemoveItem
    (375, 2), // SetItemIrremovable
    (301, 2), // SetItemStackSize
    (645, 2), // SetItemDamaged
    (340, 3), // LoadItemsFromTemplate: no items are made yet
    (345, 1), // StorePartyInventory
    (346, 2), // StoreFollowerInventory
    (347, 1), // RestorePartyInventory
    (348, 2), // RestoreFollowerInventory
    (780, 2), // AddItemVisualEffect: not drawn yet
    (782, 2), // RemoveItemVisualEffect
    (783, 1), // RemoveAllItemVisualEffects
    (172, 2), // SetItemHeraldry
    (191, 3), // SetItemAbilityId
];

/// The stores' values kept on the store object, by getter, setter, key and default. A store
/// template (.utm) has MarkUp and MarkDown, which the host gives where it reads them; the money and
/// the most it pays are not in the templates, so -1, "infinite" (SetStoreMoney's doc comment), is
/// taken for both; 100% for a mark-up or mark-down never given.
const STORES: &[(u16, u16, &str, i32)] = &[
    (448, 449, "store_money", -1),
    (450, 451, "store_max_buy_price", -1),
    (452, 453, "store_markup", 100),
    (313, 314, "store_markdown", 100),
];

/// GetItemsInInventory's number (script.ldf).
const ITEMS_IN_INVENTORY: u16 = 180;

impl Functions<'_> {
    pub(crate) fn item_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        if GETTERS.contains(&command) {
            m.pop_object()?;
            m.push(Value::Int(0));
            return Ok(());
        }
        // A store's values: kept on it for when stores are played.
        if let Some(&(_, _, key, default)) = STORES.iter().find(|s| s.0 == command) {
            let store = m.pop_object()?;
            let v = self.world.get(store).and_then(|o| o.state.get(key)).copied();
            m.push(Value::Int(v.unwrap_or(default)));
            return Ok(());
        }
        if let Some(&(_, _, key, _)) = STORES.iter().find(|s| s.1 == command) {
            let store = m.pop_object()?;
            let v = m.pop_int()?;
            if let Some(o) = self.world.get_mut(store) {
                o.state.insert(key, v);
            }
            return Ok(());
        }
        match command {
            404 => {
                // GetMaxInventorySize: the party's, for OBJECT_INVALID (the player) or a creature;
                // -1 for anything else, as the exe answers where there is no creature.
                let o = m.pop_object()?;
                let creature = o == OBJECT_INVALID || self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature);
                m.push(Value::Int(if creature { self.world.max_inventory } else { -1 }));
                return Ok(());
            }
            405 => {
                let size = m.pop_int()?;
                m.pop_object()?;
                self.world.max_inventory = size;
                return Ok(());
            }
            _ => {}
        }
        let args = arity(command).expect("listed");
        for _ in 0..args {
            m.pop()?;
        }
        match command {
            // GetItemsInInventory: an empty object[].
            ITEMS_IN_INVENTORY => m.push(Value::Array(0x43, Vec::new())),
            // EquipItem, UnequipItem: failed.
            392 | 393 => m.push(Value::Int(0)),
            // CreateItemOnObject, GetItemPossessedBy: no item.
            212 | 675 => m.push(Value::Object(OBJECT_INVALID)),
            // GetItemPropertyPower, CountItemsByTag.
            784 | 380 => m.push(Value::Int(0)),
            // GetItemStat.
            305 => m.push(Value::Float(0.0)),
            // GetItemProperties, GetItemVisualEffectsIDs: an empty int[].
            316 | 781 => m.push(Value::Array(0x40, Vec::new())),
            // GetItemSubItems: an empty object[], "no slots available to attach items".
            821 => m.push(Value::Array(0x43, Vec::new())),
            // GetItemAttackRating.
            134 => m.push(Value::Float(0.0)),
            // CanUseItem: whether the creature meets all the item's requirements; there is no
            // item to meet them for, so FALSE (no shipped script calls it; the item usability
            // event's answer, SetCanUseItem, is creature.rs's).
            812 => m.push(Value::Int(0)),
            // ScaleEquippedItems: no items to scale.
            386 => {}
            c if NOTHING_YET.iter().any(|n| n.0 == c) => {}
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

pub(crate) fn arity(command: u16) -> Option<u8> {
    if GETTERS.contains(&command) {
        return Some(1);
    }
    if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
        return Some(args);
    }
    if STORES.iter().any(|s| s.0 == command) {
        return Some(1);
    }
    if STORES.iter().any(|s| s.1 == command) {
        return Some(2);
    }
    Some(match command {
        ITEMS_IN_INVENTORY => 5,
        392 => 4,
        393 => 2,
        212 => 6,
        784 => 3,
        386 => 2,
        675 | 380 => 2,       // GetItemPossessedBy, CountItemsByTag
        305 | 316 => 2,       // GetItemStat, GetItemProperties
        404 => 1,             // GetMaxInventorySize
        405 => 2,             // SetMaxInventorySize
        134 | 781 | 821 => 1, // GetItemAttackRating, GetItemVisualEffectsIDs, GetItemSubItems
        812 => 2,             // CanUseItem
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::functions::Functions;
    use crate::machine::{Machine, Op, Script};
    use crate::value::{OBJECT_INVALID, Value};
    use crate::world::World;

    #[test]
    fn inventory_size_kept_and_items_none() {
        let mut world = World::default();
        // SetMaxInventorySize(80, OBJECT_INVALID); then GetMaxInventorySize(OBJECT_INVALID),
        // CountItemsByTag(OBJECT_SELF, "x") and GetItemPossessedBy(OBJECT_SELF, "x") left on the
        // stack.
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Object(OBJECT_INVALID)),
                Op::Const(Value::Int(80)),
                Op::Action { command: 405, args: 2 },
                Op::Const(Value::Object(OBJECT_INVALID)),
                Op::Action { command: 404, args: 1 },
                Op::Const(Value::String(Arc::from("x"))),
                Op::Const(Value::Object(0)),
                Op::Action { command: 380, args: 2 },
                Op::Const(Value::String(Arc::from("x"))),
                Op::Const(Value::Object(0)),
                Op::Action { command: 675, args: 2 },
                Op::Retn,
            ],
        ));
        let hero = world.hero();
        let mut machine = Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        assert_eq!(
            machine.stack(),
            [Value::Int(80), Value::Int(0), Value::Object(OBJECT_INVALID)]
        );
        assert_eq!(world.max_inventory, 80);
    }

    #[test]
    fn stores_keep_their_values() {
        use crate::combat::tests::call;
        use crate::world::ObjectType;
        use Value::{Int as I, Object as O};
        let mut w = World::default();
        let store = w.add(ObjectType::Store, "store", "store", w.module(), [0.0; 3]);
        // Infinite money and no price limit, 100% mark-up and mark-down, until set.
        assert_eq!(call(&mut w, store, 448, &[O(store)]), [I(-1)]);
        assert_eq!(call(&mut w, store, 450, &[O(store)]), [I(-1)]);
        assert_eq!(call(&mut w, store, 452, &[O(store)]), [I(100)]);
        call(&mut w, store, 449, &[O(store), I(500)]);
        call(&mut w, store, 451, &[O(store), I(90)]);
        call(&mut w, store, 453, &[O(store), I(150)]);
        call(&mut w, store, 314, &[O(store), I(25)]);
        assert_eq!(call(&mut w, store, 448, &[O(store)]), [I(500)]);
        assert_eq!(call(&mut w, store, 450, &[O(store)]), [I(90)]);
        assert_eq!(call(&mut w, store, 452, &[O(store)]), [I(150)]);
        assert_eq!(call(&mut w, store, 313, &[O(store)]), [I(25)]);
        // No item: no sub-items, no stack, cannot be used.
        assert_eq!(
            call(&mut w, store, 821, &[O(OBJECT_INVALID)]),
            [Value::Array(0x43, vec![])]
        );
        assert_eq!(call(&mut w, store, 299, &[O(OBJECT_INVALID)]), [I(0)]);
        assert_eq!(call(&mut w, store, 812, &[O(store), O(OBJECT_INVALID)]), [I(0)]);
    }
}
