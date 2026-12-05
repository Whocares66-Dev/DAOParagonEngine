//! `ListItemLocation` and `Inventory` as the world keeps them: whose backpack an object's is, and its slots.

use crate::game::party::membership;
use crate::save::labels;
use crate::world::World;
use crate::world::state::object::ObjectType;
use crate::world::state::record::{Handle, Sink, Width};

/// MaxItems (16226), a list location's most slots in its save: written after its list (`ListItemLocation::SaveItemList`
/// 0x007CA810), read before it (`ListItemLocation::LoadItemList` 0x007CA990).
pub const MAX_ITEMS: Handle<i32> = Handle::saved(labels::MAX_ITEMS, Width::I32);

impl World {
    /// The object that holds a creature's backpack and purse: the party object for a member of the party
    /// pool (`CCParty`+0x20C, the one `Inventory` the creature's +0xBF0 is replaced with on joining the pool,
    /// 0x0063A020 to 0x006A8C10: DAOLib dev/script_commands/inventory.md), else the object itself (a
    /// creature outside the pool, a placeable, a store). The party's `inventory` is its backpack and plot
    /// items (a plot item's flag sends it to the `Inventory`'s +0x18 location; one list here, told apart by
    /// the flag), its [`Purse`](crate::world::state::object::Purse) the purse (+0x28, copper) and the backpack's +0x28.
    /// Equipment stays on each creature (+0xBE0).
    pub fn pack_of(&self, o: u32) -> u32 {
        if self.get(o).is_some_and(|c| c.kind == ObjectType::Creature) && membership::in_pool(self, o) {
            self.party
        } else {
            o
        }
    }

    /// What an object's backpack holds, in order: the shared one for a pool member.
    pub fn backpack(&self, o: u32) -> &[u32] {
        self.get(self.pack_of(o)).map_or(&[], |p| &p.inventory)
    }

    /// A container's most slots as a load gives them (`ListItemLocation::LoadItemList` 0x007CA990 reads MaxItems, 16226, into the
    /// location's +0x28 before its list).
    pub fn set_max_slots(&mut self, o: u32, slots: i32) {
        if let Some(p) = self.get_mut(o) {
            p.purse.max_slots = slots;
        }
    }

    /// The backpack's most slots (`GetMaxInventorySize`; the `ListItemLocation` constructor 0x007CAAE0
    /// gives 0x60 = 96, which a script's `SetMaxInventorySize` changes).
    pub fn max_slots(&self, o: u32) -> i32 {
        self.get(self.pack_of(o))
            .map_or(crate::game::items::loot::BACKPACK_MAX as i32, |p| p.purse.max_slots)
    }

    /// `ListItemLocation::SaveItemList` (0x007CA810), its own part: after the list's items (`ItemLocation::SaveItemList`
    /// 0x00761D10, called at 0x007CA823) the location's most slots are set as MaxItems (`SetInt32(0x3F62)` at 0x007CA840)
    /// whatever they are, a script's limit, 0 and no limit alike, with no `HasField` before it (the sink sets nothing in a
    /// struct whose template lacks the field).
    pub fn save_max_slots(&self, o: u32, s: &mut dyn Sink) {
        MAX_ITEMS.write_save(s, &self.max_slots(o));
    }

    /// Whether an object's items are kept in an `Inventory` (a creature's, the party's: with the plot items' and the
    /// money's locations apart, and recipes) rather than a plain `ItemRepository` (a placeable's, a store's).
    pub fn is_inventory(&self, o: u32) -> bool {
        self.get(self.pack_of(o))
            .is_some_and(|p| matches!(p.kind, ObjectType::Creature | ObjectType::Party))
    }

    /// The entries of an object's backpack that count against the limit: an `Inventory` keeps plot items and copper in
    /// locations of their own (+0x18, +0x28), a repository has none.
    pub fn backpack_entries(&self, o: u32) -> usize {
        let inventory = self.is_inventory(o);
        self.backpack(o)
            .iter()
            .filter(|&&i| {
                !inventory
                    || self
                        .get(i)
                        .and_then(|o| o.item.as_ref())
                        .is_some_and(|i| !i.plot && i.base_item != crate::game::items::loot::COPPER)
            })
            .count()
    }
}
