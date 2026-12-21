//! `ListItemLocation` and `Inventory` as the world keeps them: what an object holds and wears ([`Holdings`]), whose
//! backpack an object's is, and its slots.

use crate::game::items::ItemData;
use crate::game::items::inventory::InventoryList;
use crate::game::party::membership;
use crate::world::World;
use crate::world::state::object::{ObjectType, Purse};
use crate::world::state::record;
use bevy_ecs::reflect::ReflectComponent;
use std::collections::BTreeMap;

/// What an object holds and wears: a creature's equipment (`CCCreature` +0xBE0, the slots of its active weapon set and
/// the weapons of the other), and what its `Inventory` keeps (+0xBF0: the backpack's and the plot items' locations,
/// +0x8 and +0x18, the money +0x28, the recipes +0x38) or a placeable's or a store's `ItemRepository`. A component of
/// the object's entity beside its [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5).
/// Every object is made with one ([`World::add_as`], [`Holdings::made`]), as every object held these fields while they
/// were `Object`'s.
///
/// The rules reach it by the object's id ([`World::holdings`], [`World::holdings_mut`]); a host through
/// `Query<&Holdings>` on the object's entity, which a drawing's `Draws` names. A write marks this component changed,
/// not the object.
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::component::Component, bevy_reflect::Reflect)]
#[reflect(Component)]
pub struct Holdings {
    /// A creature's equipped items by slot (`INVENTORY_SLOT_*`): its active weapon set's.
    pub equipped: BTreeMap<i32, u32>,
    /// The weapons of its weapon sets not active, by (set, slot).
    #[reflect(ignore)]
    pub weapon_sets: BTreeMap<(i32, i32), u32>,
    /// What it holds and has not equipped: a creature's backpack, a placeable's or a store's contents, in the order
    /// they came. A member of the party pool has none of its own: its backpack is the party object's
    /// ([`World::pack_of`]); read and write it through [`World::backpack`] and `Functions::put_in`.
    pub inventory: Vec<u32>,
    /// The recipes its `Inventory` has learnt (+0x38), in the order learnt, none twice: a creature's own, the party
    /// object's the party's (`CCParty+0x20C`, the one crafting uses: [`World::party_recipes`]). An object with no
    /// `Inventory` has none.
    pub recipes: Vec<i32>,
    /// Its purse and its backpack's size, where its items are kept in an `Inventory` or an `ItemRepository`.
    #[reflect(ignore)]
    pub purse: Purse,
}

impl Holdings {
    /// EquipmentItemIteratorImpl (0x00797510, 0x007972B0) yields (item, slot, set).
    /// Live slots have set -1, followed by the stowed slots in set order.
    pub(crate) fn equipment(&self) -> impl Iterator<Item = (u32, i32, i32)> + '_ {
        let live = self.equipped.iter().map(|(&slot, &item)| (item, slot, -1));
        let stowed = self.weapon_sets.iter().map(|(&(set, slot), &item)| (item, slot, set));
        live.chain(stowed)
    }

    pub(crate) fn equipped_items(&self) -> impl Iterator<Item = u32> + '_ {
        self.equipment().map(|(item, _, _)| item)
    }

    /// What an object of `kind` holds as it is made: nothing, in a purse of the backpack's size, a store's unlimited
    /// ([`Purse::store`]).
    pub fn made(kind: ObjectType) -> Self {
        Self {
            purse: if kind == ObjectType::Store {
                Purse::store()
            } else {
                Purse::default()
            },
            ..Self::default()
        }
    }

    /// Its records, each by its name and as its fields' view ([`record::view`]): what the remote control prints, with
    /// the object's ([`Object::records`](crate::world::state::object::Object::records)).
    pub fn records(&self) -> Vec<(&'static str, record::Value)> {
        vec![("purse", record::Value::Record(record::view(&self.purse)))]
    }

    /// One field of its records stored by its path, `record.field`, as
    /// [`Object::set_field`](crate::world::state::object::Object::set_field) stores the object's. False, with nothing
    /// stored, for a path none of its records has.
    pub fn set_field(&mut self, path: &str, value: record::Value) -> bool {
        match path.split_once('.') {
            Some(("purse", rest)) => record::set(&mut self.purse, rest, value),
            _ => false,
        }
    }

    /// The value of a field of its records by its path, as [`Self::set_field`] names it; none for a path none of its
    /// records has.
    pub fn field(&self, path: &str) -> Option<record::Value> {
        match path.split_once('.')? {
            ("purse", rest) => record::get(&self.purse, rest),
            _ => None,
        }
    }
}

impl World {
    /// What the object of id `id` holds and wears, whatever its kind; none for an id naming no object.
    pub fn holdings(&self, id: u32) -> Option<&Holdings> {
        let entity = self.entity_of(id)?;
        self.ecs().get::<Holdings>(entity)
    }

    /// [`World::holdings`], to change them.
    pub fn holdings_mut(&mut self, id: u32) -> Option<&mut Holdings> {
        let entity = self.entity_of(id)?;
        self.ecs_mut()
            .get_mut::<Holdings>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }
}

impl World {
    /// The object that holds a creature's backpack and purse: the party object for a member of the party
    /// pool (`CCParty`+0x20C, the one `Inventory` the creature's +0xBF0 is replaced with on joining the pool,
    /// 0x0063A020 to 0x006A8C10: DAOLib dev/script_commands/inventory.md), else the object itself (a
    /// creature outside the pool, a placeable, a store). The party's `inventory` is its backpack and plot
    /// items (a plot item's flag sends it to the `Inventory`'s +0x18 location; one list here, told apart by
    /// the flag), its [`Purse`] the purse (+0x28, copper) and the backpack's +0x28.
    /// Equipment stays on each creature (+0xBE0).
    pub fn pack_of(&self, o: u32) -> u32 {
        if crate::game::combat::is_creature(self, o) && membership::in_pool(self, o) {
            self.party()
        } else {
            o
        }
    }

    /// What an object's backpack holds, in order: the shared one for a pool member.
    pub fn backpack(&self, o: u32) -> &[u32] {
        self.holdings(self.pack_of(o)).map_or(&[], |p| &p.inventory)
    }

    /// The party's `Backpack` (its `Inventory`'s +0x8, `GetBackpack`), in order: the items of its one list here that
    /// `Inventory::FindLocationFor` (0x0073F710) files there, neither a plot item (+0x18) nor copper (+0x28). The
    /// inventory's and the store's `PartyBackpackView` (0x00731330, `GUIStore` 0x007296B0) and the craft (0x0073FF6C)
    /// are over it.
    pub fn party_backpack(&self) -> Vec<u32> {
        self.inventory_list(self.party(), InventoryList::Backpack).collect()
    }

    /// The party's `PlotItems` (its `Inventory`'s +0x18, `GetPlotItems`), in order: the inventory's
    /// `PartyPlotItemsView` (0x007313A2) is over it.
    pub fn party_plot_items(&self) -> Vec<u32> {
        self.inventory_list(self.party(), InventoryList::PlotItems).collect()
    }

    /// Fill both party lists in inventory order and count occupied slots in one walk.
    /// The store only needs the backpack.
    pub fn party_inventory_lists(&self, backpack: &mut Vec<u32>, mut plot: Option<&mut Vec<u32>>) -> usize {
        backpack.clear();
        if let Some(ids) = &mut plot {
            ids.clear();
        }
        let mut slots = 0;
        for (id, data) in self.inventory_items(self.party()) {
            match InventoryList::of(data, true) {
                InventoryList::Backpack => {
                    backpack.push(id);
                    slots += usize::from(data.takes_backpack_slot(true));
                }
                InventoryList::PlotItems => {
                    if let Some(ids) = &mut plot {
                        ids.push(id);
                    }
                }
                InventoryList::Money => {}
            }
        }
        slots
    }

    fn inventory_items(&self, owner: u32) -> impl Iterator<Item = (u32, &ItemData)> {
        self.backpack(owner)
            .iter()
            .filter_map(move |&id| Some((id, self.item(id)?)))
    }

    /// One location in inventory order, with the item data used to identify its location.
    pub(crate) fn inventory_entries(&self, owner: u32, list: InventoryList) -> impl Iterator<Item = (u32, &ItemData)> {
        let is_party = self.is_party_inventory(owner);
        self.inventory_items(owner)
            .filter(move |&(_, data)| InventoryList::of(data, is_party) == list)
    }

    /// The item IDs in one location, in inventory order.
    pub(crate) fn inventory_list(&self, owner: u32, list: InventoryList) -> impl Iterator<Item = u32> + '_ {
        self.inventory_entries(owner, list).map(|(id, _)| id)
    }

    /// A container's most slots as a load gives them (`ListItemLocation::LoadItemList` 0x007CA990 reads MaxItems,
    /// 16226, into the location's +0x28 before its list).
    pub fn set_max_slots(&mut self, o: u32, slots: i32) {
        if let Some(p) = self.holdings_mut(o) {
            p.purse.max_slots = slots;
        }
    }

    /// The backpack's most slots (`GetMaxInventorySize`; the `ListItemLocation` constructor 0x007CAAE0
    /// gives 0x60 = 96, which a script's `SetMaxInventorySize` changes).
    pub fn max_slots(&self, o: u32) -> i32 {
        self.holdings(self.pack_of(o))
            .map_or(crate::game::items::loot::BACKPACK_MAX as i32, |p| p.purse.max_slots)
    }

    /// Whether `o`'s inventory is the party's shared inventory (`IsPartyInventory(ownerId)` in `Inventory::Add`
    /// 0x00740950): the party object itself and every member of the party pool.
    pub(crate) fn is_party_inventory(&self, o: u32) -> bool {
        self.pack_of(o) == self.party()
    }

    /// Whether an object's items are kept in an `Inventory` (a creature's, the party's: with the plot items' and the
    /// money's locations apart, and recipes) rather than a plain `ItemRepository` (a placeable's, a store's).
    pub fn is_inventory(&self, o: u32) -> bool {
        self.get(self.pack_of(o))
            .is_some_and(|p| matches!(p.kind, ObjectType::Creature | ObjectType::Party))
    }

    /// The entries of an object's backpack that count against the limit: an `Inventory` keeps plot items (and party
    /// copper) in locations of their own (+0x18, +0x28), a repository has none.
    pub fn backpack_entries(&self, o: u32) -> usize {
        let inventory = self.is_inventory(o);
        self.backpack(o)
            .iter()
            .filter(|&&i| !inventory || super::inventory::in_backpack(self, o, i))
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::items::SLOT_MAIN;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;

    /// Fixture: the money held.
    const MONEY: i32 = 7;

    /// A creature made, wearing one item in its main hand, carrying another and holding [`MONEY`]; its id and its two
    /// items'.
    fn holding(w: &mut World) -> (u32, u32, u32) {
        let c = w.add(ObjectType::Creature, "c", "", OBJECT_INVALID, Vec3::ZERO);
        let worn = w.add(ObjectType::Item, "worn", "", OBJECT_INVALID, Vec3::ZERO);
        let carried = w.add(ObjectType::Item, "carried", "", OBJECT_INVALID, Vec3::ZERO);
        let held = w.holdings_mut(c).unwrap();
        held.equipped.insert(SLOT_MAIN, worn);
        held.inventory.push(carried);
        held.purse.money = MONEY;
        (c, worn, carried)
    }

    /// What the object of id `id` wears in its main hand, carries and holds in money; none for an id naming no object.
    fn held(w: &World, id: u32) -> Option<(Option<u32>, Vec<u32>, i32)> {
        w.holdings(id)
            .map(|h| (h.equipped.get(&SLOT_MAIN).copied(), h.inventory.clone(), h.purse.money))
    }

    /// When an object is made it shall hold and wear nothing, a store with a purse of no limit and any other object
    /// with one of the backpack's size; what it is given shall be found by the object's id, on the object's own entity;
    /// once the object is destroyed its id shall find nothing.
    #[test]
    fn an_objects_holdings_are_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let made = w.add(ObjectType::Placeable, "made", "", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(w.holdings(made), Some(&Holdings::default()), "made with nothing");
        let store = w.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(
            w.holdings(store).map(|h| h.purse.clone()),
            Some(Purse::store()),
            "a store's"
        );
        let (c, worn, carried) = holding(&mut w);
        assert_eq!(held(&w, c), Some((Some(worn), vec![carried], MONEY)));
        let entity = w.entity_of(c).unwrap();
        assert_eq!(
            w.ecs().get::<Holdings>(entity).map(|h| h.purse.money),
            Some(MONEY),
            "on its entity"
        );
        w.destroy(c);
        assert_eq!(held(&w, c), None, "gone with the object");
    }

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each object shall bring what it
    /// holds and wears.
    #[test]
    fn a_world_moved_in_brings_each_objects_holdings() {
        let mut made = World::default();
        let (c, worn, carried) = holding(&mut made);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(held(world, c), Some((Some(worn), vec![carried], MONEY)));
    }
}
