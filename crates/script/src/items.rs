//! Script functions of items (dev/plan.md, workstream 3). Items are not objects of the world yet
//! (a creature's inventory and equipment are not given to it), so every item a script asks of
//! is no item: its properties read 0, an inventory is empty, equipping fails and nothing is made.

use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{OBJECT_INVALID, Value};

/// The getters of an item's own values (one object, an int back): base type, stack size, equip
/// slot, indestructible, material, value, unique, stealable, ability.
const GETTERS: &[u16] = &[135, 300, 358, 378, 136, 291, 368, 641, 190];

impl Functions<'_> {
    pub(crate) fn item_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        if GETTERS.contains(&command) {
            m.pop_object()?;
            m.push(Value::Int(0));
            return Ok(());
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
            // CreateItemOnObject: nothing made.
            212 => m.push(Value::Object(OBJECT_INVALID)),
            // GetItemPropertyPower.
            784 => m.push(Value::Int(0)),
            // ScaleEquippedItems: no items to scale.
            386 => {}
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// GetItemsInInventory's number (script.ldf).
const ITEMS_IN_INVENTORY: u16 = 180;

pub(crate) fn arity(command: u16) -> Option<u8> {
    if GETTERS.contains(&command) {
        return Some(1);
    }
    Some(match command {
        ITEMS_IN_INVENTORY => 5,
        392 => 4,
        393 => 2,
        212 => 6,
        784 => 3,
        386 => 2,
        _ => return None,
    })
}
