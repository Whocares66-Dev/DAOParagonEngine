//! `ListItemLocation` and `Inventory` as the world keeps them: whose backpack an object's is, and its slots.

use crate::world::World;
use crate::world::state::object::ObjectType;

/// script.ldf's `EVENT_TYPE_GAMEMODE_CHANGE`, raised to the module when the game mode changes.
/// An inventory owner's state key: its backpack's most slots (`SetMaxInventorySize`, 0x007CA4F0).
pub(crate) const MAX_SLOTS: &str = "max_inventory";

impl World {
    /// The object that holds a creature's backpack and purse: the party object for a member of the party
    /// pool (`CCParty`+0x20C, the one `Inventory` the creature's +0xBF0 is replaced with on joining the pool,
    /// 0x0063A020 to 0x006A8C10: DAOLib dev/script_commands/inventory.md), else the object itself (a
    /// creature outside the pool, a placeable, a store). The party's `inventory` is its backpack and plot
    /// items (a plot item's flag sends it to the `Inventory`'s +0x18 location; one list here, told apart by
    /// the flag), its state "money" the purse (+0x28, copper), its state `MAX_SLOTS` the backpack's +0x28.
    /// Equipment stays on each creature (+0xBE0).
    pub fn pack_of(&self, o: u32) -> u32 {
        if self.get(o).is_some_and(|c| c.kind == ObjectType::Creature)
            && crate::game::party::membership::in_pool(self, o)
        {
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
            p.state.insert(MAX_SLOTS, slots);
        }
    }

    /// The backpack's most slots (`GetMaxInventorySize`; the `ListItemLocation` constructor 0x007CAAE0
    /// gives 0x60 = 96, which a script's `SetMaxInventorySize` changes).
    pub fn max_slots(&self, o: u32) -> i32 {
        let Some(p) = self.get(self.pack_of(o)) else {
            return crate::game::items::loot::BACKPACK_MAX as i32;
        };
        // A store's template load sets its repository's limit to -1, unlimited (`Store::ReadFields` 0x007EBDD0, ITEMS.md).
        let default = if p.kind == ObjectType::Store {
            -1
        } else {
            crate::game::items::loot::BACKPACK_MAX as i32
        };
        p.state.get(MAX_SLOTS).copied().unwrap_or(default)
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

    /// Who an inventory's events (INVENTORY_ADDED, INVENTORY_REMOVED) go to. An object's own inventory:
    /// the object. The party's shared one (CCParty+0x20C, every pool member's +0xBF0): the party object
    /// first, then the main controlled creature, never the creature that took or gave (the backpack's
    /// owner id at +4 is the party's; its possessor callbacks 0x006313A0 / 0x00631470 raise the event to
    /// the party by 0x00763390, then to GetMainControlled 0x005D5CA0 by 0x00763100, unless the global
    /// flag 2 is set, as a pool join's move sets it; lib-agent-2's reading, 2026-10-19,
    /// lib-agent-2-pinv-events.md). So player_core's ADDED handler, the one that sends
    /// CAMPAIGN_ITEM_ACQUIRED, runs on whoever is controlled.
    pub fn inventory_recipients(&self, o: u32) -> Vec<u32> {
        let holder = self.pack_of(o);
        if holder != self.party {
            return vec![holder];
        }
        let mut to = vec![self.party];
        let controlled = crate::game::party::selection::controlled(self);
        if self.get(controlled).is_some() && controlled != self.party {
            to.push(controlled);
        }
        to
    }
}
