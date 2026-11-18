//! An item's places: how an item is made, put into a place, taken out of it and moved between places.
//!
//! A place is a list (a creature's or the party's backpack and plot items, a placeable's or a store's stock) or a slot of
//! a creature's equipment (equipment.rs). An item is in at most one place at a time, and every taker goes through the same
//! two steps the exe has:
//! 1. the removal ([`Functions::take_item`], `ItemLocation::Remove` 0x007619E0): out of its place, its wearer's numbers
//!    taken off where it was worn, then the owner told (owner_told.rs);
//! 2. the add ([`Functions::add_item`], `Inventory::Add` 0x00740950 and `ItemLocation::Add` 0x00762240): money and recipes
//!    taken by the party's inventory, else merged onto stacks (stacking.rs) or placed, then the owner told.
//!
//! A move ([`Functions::move_into`], `ItemLocation::MoveItemTo` 0x00762990) asks the destination for room before anything
//! moves, so a refused move leaves the item where it was. The global item flags (`g_inventoryFlags` 0x00C371B4,
//! [`Functions::with_flags`]) are how a taker says how: no events, no room asked, no merging, no newly-acquired mark.
//!
//! Here too: making an item from its template and from a creature's or a placeable's template lists, the lists of what an
//! object holds as the script commands walk them, and a removal of part of a stack.

use super::equipment::{EQUIP_NO, EQUIP_OK, EQUIP_UNUSABLE};
use super::loot::COPPER;
use super::stacking::{ItemRecords, Removal};
use super::{
    ADD_ITEM_TO, BITM_BASE, ItemData, NO_ALERT, NO_CAN_ADD, NO_EVENTS, NO_NEW_MARK, NO_WRAPPER_CHECK, OPTION_BACKPACK,
    OPTION_EQUIPPED, TemplateItem,
};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    /// A bitm_base int of an item's base item.
    pub(crate) fn base_column(&self, item: u32, column: &str) -> Option<i32> {
        let base = crate::game::items::inventory::item(self.game.world, item)?.base_item;
        self.game.tables?.m2da_int(BITM_BASE, column, base, "")
    }

    /// An item's count where items are counted: its stack for one that stacks, else 1.
    pub(crate) fn count_of(&self, item: u32) -> i32 {
        if self.stacks(item) {
            crate::game::items::inventory::item(self.game.world, item).map_or(0, |i| i.stack)
        } else {
            1
        }
    }

    /// What can hold items (the exe's item possessor, 0x005D5C20: a creature, a placeable, the
    /// party or a store).
    pub(crate) fn possessor(&self, o: u32) -> bool {
        self.game.world.get(o).is_some_and(|o| {
            matches!(
                o.kind,
                ObjectType::Creature | ObjectType::Placeable | ObjectType::Store | ObjectType::Party
            )
        })
    }

    /// A bitm_base float of an item's base item.
    pub(super) fn base_float(&self, item: u32, column: &str) -> Option<f32> {
        let base = crate::game::items::inventory::item(self.game.world, item)?.base_item;
        self.game.tables?.m2da_float(BITM_BASE, column, base, "")
    }

    /// Makes an item from its template, held by no one; none where there is no such template. The template's fields are
    /// the item's as `CCItem::ReadFields` (0x007572D0) reads them (`ItemData::of`). Left of that load:
    /// - where bitm_base is not there or has no row for the base item it stops after Description and InvSubgroup and
    ///   answers 0 (0x0075744B, 0x00757468); what `CCItem::LoadTemplate` (0x00755820) hands on to its callers, whose code
    ///   says what becomes of such an item, not the load's. Here the item is made with all its fields;
    /// - Droppable, Stealable (0x00757884, 0x007578A3, default 0) and StackSize (0x007574FE, default the item's own): no
    ///   item template of the install has the fields (crates/daolib-sys/tests/templates.rs), so the defaults are what is
    ///   read;
    /// - Icon, cut at its first '.', into +0x48C (0x00757870), and the int into +0x468 (0x007575C7, its label the
    ///   string at 0x00B1C864): `ItemTemplate` holds neither: the views read the icon from the template's file
    ///   (crates/paragon/src/ui/gui.rs), and nothing of core reads +0x468;
    /// - the on-hit property's two fields in the install's templates: the load's rule for them is `ItemData::of`'s, but
    ///   their labels are the strings at 0x00B1C840 and 0x00B1C834, which the load's code does not hold, so the install's
    ///   reader gives the reads' defaults (`ItemTemplate::on_hit`);
    /// - a template with no PropertiesList, which gets no on-hit property either (0x0075768E): every item template of
    ///   the install has the list.
    pub(crate) fn make_item(&mut self, resref: &str) -> Option<u32> {
        let resref = resref.to_ascii_lowercase();
        let resref = resref.strip_suffix(".uti").unwrap_or(&resref);
        let t = self.game.tables?.item_template(resref)?;
        // `CCItem::LoadTemplate` (0x00755820) is called with no tag by both its callers (`CreateFromTemplate` 0x00757F0F,
        // `MakeAmmunition` 0x006A0855), so the tag is the template's Tag alone: `CCObject::ReadFields` (0x0069AAD0) assigns
        // only a Tag read non-empty, over the empty string the object was made with (`CCObject::CCObject` 0x00699670), so a
        // template with no Tag makes an item with an empty one.
        let id = self
            .game
            .world
            .add(ObjectType::Item, &t.tag, resref, OBJECT_INVALID, Vec3::ZERO);
        let o = self.game.world.get_mut(id)?;
        o.item = Some(ItemData::of(&t));
        o.script = t.script;
        o.locals = t.locals;
        // The template load sets the material through SetItemMaterialType (0x007572D0 calls 0x00756540 at 0x00757558),
        // which sizes the rune slots.
        self.fit_runes(id);
        // The template load's last step counts the Cost (0x0075795C).
        self.recalculate_cost(id);
        Some(id)
    }

    /// Puts an item in an object's inventory (the backpack): the party's for a pool member, which then
    /// is the item's owner (the exe's item +0x4A8 names the inventory's owner); the item takes the
    /// object's area and place.
    pub(crate) fn put_in(&mut self, to: u32, item: u32) {
        // The party's OnItemAdded (0x006313A0) gives the pool the item's ability.
        if self.place_in(to, item) && self.game.world.pack_of(to) == self.game.world.party() {
            crate::game::party::item_abilities::on_item_added(self.game.world, item);
        }
    }

    /// [`Self::put_in`]'s placement alone, the pool given no ability: whether the item is new to the inventory.
    fn place_in(&mut self, to: u32, item: u32) -> bool {
        let holder = self.game.world.pack_of(to);
        // An `Inventory` keeps its backpack, its plot items and its money in three locations and lists them in that order
        // (`Inventory` slot 3 0x00740430, inventory.md), so a backpack item arriving goes before the plot items that are
        // in the one list here, and a restore does not leave them first.
        let at = (self.game.world.is_inventory(holder) && self.in_backpack(item)).then(|| {
            let held = &self.game.world.get(holder).map_or(&[][..], |o| &o.inventory[..]);
            held.iter().position(|&i| !self.in_backpack(i)).unwrap_or(held.len())
        });
        let Some(o) = self.game.world.get_mut(holder) else {
            return false;
        };
        let added = !o.inventory.contains(&item);
        if added {
            o.inventory.insert(at.unwrap_or(o.inventory.len()), item);
        }
        let (area, position) = self
            .game
            .world
            .get(to)
            .map_or((OBJECT_INVALID, Vec3::ZERO), |o| (o.area, o.position));
        if let Some(o) = self.game.world.get_mut(item) {
            o.area = area;
            o.position = position;
            if let Some(i) = &mut o.item {
                i.owner = holder;
            }
        }
        added
    }

    /// Takes an item off whoever holds it: out of its slot (what its stats added taken off) or
    /// its inventory. Answers the holder, the slot it was equipped in (of the active set) and the
    /// weapon set it was equipped in (any set), for the caller to run the equipment's remove
    /// callback ([`Self::equipment_on_item_removed`]) once the item is where it goes.
    pub(crate) fn detach(&mut self, item: u32) -> (u32, Option<i32>, Option<i32>) {
        let owner = crate::game::items::inventory::item(self.game.world, item).map_or(OBJECT_INVALID, |i| i.owner);
        let set = self.set_of(owner, item);
        let mut slot = None;
        if let Some(o) = self.game.world.get_mut(owner) {
            slot = o.equipped.iter().find(|(_, i)| **i == item).map(|(s, _)| *s);
            if let Some(s) = slot {
                o.equipped.remove(&s);
            }
            o.weapon_sets.retain(|_, i| *i != item);
            o.inventory.retain(|i| *i != item);
        }
        if slot.is_some() {
            self.remove_stats(owner, item);
        }
        if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
            i.owner = OBJECT_INVALID;
        }
        (owner, slot, set)
    }

    /// An item taken off whoever holds it (`take_item`: UNEQUIP, INVENTORY_REMOVED) and destroyed (the item's
    /// slot 0x198, which goes through `ForScript_RemoveItem` 0x00762100).
    pub(crate) fn remove_and_destroy(&mut self, item: u32) {
        self.take_item(item);
        self.game.world.destroy(item);
    }

    /// `CCItem::ForScript_DestroyObject` (0x00752C90), an item's slot 0x198 asked with `delay` milliseconds, its destroy due
    /// `at`: with no delay (the `JNZ` at 0x00752C9D) the item first leaves its holder (`ForScript_RemoveItem(item, -1)`,
    /// CALL 0x00752CA7: UNEQUIP, INVENTORY_REMOVED; the move it answers is dropped by `~ItemMove` 0x007616C0, which frees
    /// its own vector and string and destroys nothing), whether or not a destroy is already pending; then the base slot
    /// (`CCObject::ForScript_DestroyObject` 0x00696A60, CALL 0x00752CBB) queues the event 0xB unless one is pending
    /// ([`crate::world::destroy::queue`]). The item is destroyed only when that event is delivered, and only if destroyable
    /// ([`crate::world::destroy::deliver`]).
    pub(crate) fn for_script_destroy_object(&mut self, item: u32, delay: i32, at: f64) {
        if delay == 0 {
            self.take_item(item); // ForScript_RemoveItem(item, -1), CALL 0x00752CA7
        }
        crate::world::destroy::queue(self.game.world, item, at); // CALL 0x00696A60 at 0x00752CBB
    }

    /// One entry of a template's item list made and added (the list loader 0x00761EC0 and its entry reader
    /// `CCItem::LoadFromListEntry` 0x00753800 / `ReadEntryFields` 0x00753710, which a creature's backpack
    /// and a placeable's inventory share): the item as made from its `.uti`, with the entry's StackSize, Droppable and
    /// Stealable over it and, for a store's stock, its Infinite, before the add ([`Self::read_entry_fields`]); added through
    /// `Backpack::Add` (0x00762240), which merges it onto a stack that takes it (a template's three poultices are one
    /// stack of three). No INVENTORY_ADDED is raised: the loads run under the flag 0x2 (DAOLib dev/ITEMS.md, "A
    /// store's load"). The item made, or none where there is no such template; the item is gone where it merged.
    pub(crate) fn add_listed(&mut self, to: u32, entry: &TemplateItem) -> Option<u32> {
        let Some(item) = self.make_item(&entry.resref) else {
            self.game.print(format!("no item {}", entry.resref));
            return None;
        };
        self.read_entry_fields(item, entry);
        if self.merge_onto_stacks(to, item) {
            self.game.world.destroy(item);
        } else {
            self.put_in(to, item);
        }
        Some(item)
    }

    /// `CCItem::ReadEntryFields` (0x00753710): a list entry's fields read over the item just made from its `.uti`, each
    /// with the item's own value as the default, so an entry without the field leaves the item as it is. StackSize (an
    /// INT, `ReadFieldINT` 0x00A37050) set as read, neither clamped nor raised to 1 (`SetStackSize` 0x00752BA0, the item's
    /// slot 0x1CC); Droppable (+0x4B0), Stealable (+0x4B1) and Infinite (+0x650, its setter the slot 0x54) BYTEs
    /// (`ReadFieldBYTE` 0x00A36E90), set where not 0. The item's slot 0x64 it calls last is the empty 0x005BDCF0.
    pub(crate) fn read_entry_fields(&mut self, item: u32, entry: &TemplateItem) {
        if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
            i.stack = entry.stack.unwrap_or(i.stack);
            i.droppable = entry.droppable.unwrap_or(i.droppable);
            i.stealable = entry.stealable.unwrap_or(i.stealable);
            i.props.infinite = entry.infinite.unwrap_or(i.props.infinite);
        }
    }

    /// A placeable's template `ItemList` made into its inventory (`add_listed`). Nothing is cleared first (the
    /// list loader only appends).
    pub(crate) fn load_placeable_items(&mut self, placeable: u32, template: &str) {
        let template = template.to_ascii_lowercase();
        let template = template.strip_suffix(".utp").unwrap_or(&template);
        if self
            .game
            .world
            .get(placeable)
            .is_none_or(|o| o.kind != ObjectType::Placeable)
        {
            return;
        }
        for entry in self.game.tables.map_or_else(Vec::new, |d| d.placeable_items(template)) {
            self.add_listed(placeable, &entry);
        }
    }

    /// `LoadItemsFromTemplate`: the creature's equipped items destroyed; with `replace`, its
    /// backpack too and the template's ItemList loaded into it; then each Equip_ItemList entry
    /// made and equipped in its slot and set, into the backpack where the slot does not take it.
    pub(crate) fn load_items_from_template(&mut self, creature: u32, template: &str, replace: bool) {
        let template = template.to_ascii_lowercase();
        let template = template.strip_suffix(".utc").unwrap_or(&template);
        if self
            .game
            .world
            .get(creature)
            .is_none_or(|o| o.kind != ObjectType::Creature)
        {
            return;
        }
        let Some(items) = self.game.tables.and_then(|d| d.creature_items(template)) else {
            self.game
                .print(format!("LoadItemsFromTemplate: no template {template}"));
            return;
        };
        let held: Vec<u32> = self.game.world.get(creature).map_or_else(Vec::new, |o| {
            o.equipped.values().chain(o.weapon_sets.values()).copied().collect()
        });
        for item in held {
            self.remove_and_destroy(item);
        }
        if replace {
            // For a member of the party the creature's backpack is the party's: the exe destroys the
            // list at creature+0xBF0, which for a pool member is the shared Inventory (DAOLib
            // dev/ITEMS.md:14 with :124 and :222; "Read for DAOParagonEngine #169 (items)").
            let backpack = self.game.world.backpack(creature).to_vec();
            for item in backpack {
                self.remove_and_destroy(item);
            }
        }
        self.load_equip_item_list(creature, &items, replace);
    }

    /// `CCCreature::LoadEquipItemList` (0x006BCC30), the end of a creature's template read (`CCCreature::ReadFields` 0x006C06F0)
    /// and of `ForScript_LoadItemsFromTemplate` (0x006C1E30). It never runs while a save is being restored: it does nothing
    /// while creature +0xC58 is set, and only `CCCreature::Load` 0x006ABDC0 sets that. Paragon's restore
    /// (`savegame::apply_saved`) never calls it.
    ///
    /// Each `Equip_ItemList` entry is made from its `.uti` with the entry's fields over it (`CCItem::LoadFromListEntry`
    /// 0x00753800). An entry with no such template makes nothing (0x006BCD35). Then `CanEquipItemInSlot` (0x006AF630, at
    /// 0x006BCD5B) is asked of the entry's slot (its struct type, 0x006BCD4B). It includes the creature's use test
    /// (`CanUseItem` 0x006AE8B0), for the pool's members too: a creature's stats are read before its items (`ReadFields` at
    /// 0x006C07A3), and the scripts call `LoadItemsFromTemplate` after the stats they set.
    /// - `EQUIP_OK`: `CCCreature::Equip` (0x006BC7F0) puts the item in the slot and the entry's SetNumber (-1 where it has none,
    ///   0x006BCD64), and its add runs the on-equip. Equip's answer is ignored (0x006BCD8E): an item it refuses
    ///   stays where nothing holds it.
    /// - `EQUIP_NO` or `EQUIP_UNUSABLE`: `Backpack::AddItem` (0x00761940, at 0x006BCDAE and 0x006BCDD3) adds the item to the
    ///   backpack: the whole add under the global flag 8 (`add_item_to`), merged onto a stack that takes it or placed where
    ///   `FindLocationFor` says. Neither this function nor its callers (0x006C06F0, 0x006C1E30, 0x0065D8A0) write the global
    ///   flags, so for a pool member the party's `OnItemAdded` (0x006313A0) follows: INVENTORY_ADDED, the items alert, the
    ///   newly-acquired mark, the pack-full flag.
    ///
    /// Then, with `replace`, the template's `ItemList` is loaded into the backpack (`Backpack::LoadItemsFromTemplate` 0x00761EC0,
    /// at 0x006BCE20), after the equipped list.
    pub(crate) fn load_equip_item_list(&mut self, creature: u32, items: &super::TemplateItems, replace: bool) {
        for entry in &items.equipped {
            let Some(item) = self.make_item(&entry.resref) else {
                self.game.print(format!("LoadEquipItemList: no item {}", entry.resref));
                continue;
            };
            self.read_entry_fields(item, entry);
            match self.can_equip_item_in_slot(creature, item, entry.slot) {
                EQUIP_OK => {
                    self.with_flags(NO_WRAPPER_CHECK, |f| f.equip(creature, item, entry.slot, entry.set));
                }
                EQUIP_NO | EQUIP_UNUSABLE => {
                    super::add_item_to(self, item, creature); // 0x006BCDAE, 0x006BCDD3; its ItemMove is destroyed unused
                }
                _ => {}
            }
        }
        if replace {
            for entry in &items.backpack {
                self.add_listed(creature, entry);
            }
        }
    }

    /// `CreateItemOnObject` (0x00673630): nothing unless `count` is above 0 and the target has an inventory (a creature,
    /// placeable or store); the items made ([`Self::items_from_template`]); each tagged if a tag is given and droppable as
    /// asked; each added as loot is (`add_item`), INVENTORY_ADDED queued for each placed one (copper onto the party becomes
    /// money, no item); then a placeable target made interactive. The last item's id, or none.
    pub(crate) fn create_items(&mut self, resref: &str, target: u32, count: i32, tag: &str, droppable: bool) -> u32 {
        if count <= 0 || !self.possessor(target) {
            return OBJECT_INVALID;
        }
        let items = self.items_from_template(resref, count);
        // `VectorBackOrDefault` (0x0066DF50, CALL at 0x0067385E): the id is the made list's back, the last item
        // `CreateItemsFromTemplate` pushed (0x007595A0 pushes each in turn), not its first.
        let Some(&last) = items.last() else {
            return OBJECT_INVALID;
        };
        for item in items {
            if let Some(o) = self.game.world.get_mut(item) {
                // `CCObject::SetTag` (0x00757F65) keeps "player" for the hero alone: an item keeps the tag it had.
                if !tag.is_empty() && tag != "player" {
                    o.tag = tag.to_owned();
                }
                if let Some(i) = &mut o.item {
                    i.droppable = droppable;
                }
            }
            // Its tag given as it is made: registered under it (World::by_tag).
            if !tag.is_empty() {
                self.game.world.register(item);
            }
            // One by one through the same add as loot (0x007634B0 -> 0x00762D60 -> 0x00762C40 -> `Inventory::Add`
            // 0x00740950; DAOLib dev/ITEMS.md "Copper made by it"): copper onto a pool member goes whole to the
            // party's money, the item deleted and no INVENTORY_ADDED raised; the others are placed (or merged) and
            // INVENTORY_ADDED is queued. The flag 0x10 skips `CanAdd`, so no capacity test.
            self.add_item(item, target);
        }
        // The target's placeable cast (its slot 0x24, `CALL EAX` at 0x0067388C) not null: `SetObjectInteractive(1)`
        // (0x0069BA70, CALL at 0x00673896), so a chest given items is offered for looting.
        if self.is_placeable(target) {
            crate::game::effects::shimmer::set_object_interactive(&mut self.game, target, true);
        }
        // The id the handler reads after the add (0x0067385E): for copper a freed item's, [I] its old id.
        last
    }

    /// `CCItem::CreateItemsFromTemplate(list, tag, count)` (0x007595A0): the first item made from the template (none, and
    /// nothing, where there is no such template: 0x007595DF). A count of 1 or less (0x00759612) is that one item, its stack
    /// the template's. Else an item that stacks (`IsStackable` 0x00753C60: not made ammunition, its bitm_base StackSize
    /// above 1; 0x00759621) is split into full stacks of that size, the last holding the rest (0x0075963A); one that does
    /// not is `count` items (0x007596C3..0x00759719). Each further item is a copy of the first ([`Self::copy_from`]:
    /// `CCItem_copy` and `CopyFrom` at 0x00759698 and 0x00759706), so it has none of the template's script variables.
    pub(crate) fn items_from_template(&mut self, resref: &str, count: i32) -> Vec<u32> {
        let Some(first) = self.make_item(resref) else {
            return Vec::new();
        };
        let mut items = vec![first];
        if count <= 1 {
            return items;
        }
        if self.stacks(first) {
            let most = self.max_stack(first);
            let mut left = count;
            let mut item = first;
            loop {
                if left <= most {
                    if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
                        i.stack = left;
                    }
                    break;
                }
                if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
                    i.stack = most;
                }
                left -= most;
                let Some(next) = self.copy_from(first) else { break };
                items.push(next);
                item = next;
            }
        } else {
            for _ in 1..count {
                if let Some(copy) = self.copy_from(first) {
                    items.push(copy);
                }
            }
        }
        items
    }

    /// The items an object holds: equipped (each weapon set's) and in its backpack, by
    /// `GET_ITEMS_OPTION_*`.
    pub(crate) fn held(&self, o: u32, option: i32) -> Vec<u32> {
        let Some(object) = self.game.world.get(o) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        if option != OPTION_BACKPACK {
            items.extend(object.equipped.values().chain(object.weapon_sets.values()));
        }
        if option != OPTION_EQUIPPED {
            items.extend(self.game.world.backpack(o));
        }
        items
    }

    /// A creature's pack in the order the exe's Inventory walks it: the Backpack's items, then the PlotItems' (`Inventory::CreateIterator`
    /// 0x00740530 appends the two lists in that order; `Inventory::RemoveByTag` 0x00740430 walks them in it). An item with the plot
    /// flag is kept in PlotItems, any other in the Backpack (`Inventory::FindLocationFor` 0x0073F710 tests the byte +0x2C4 first), so the
    /// plot items go last, each group in the pack's own order.
    pub(crate) fn backpack_then_plot(&self, items: Vec<u32>) -> Vec<u32> {
        let (plot, rest): (Vec<u32>, Vec<u32>) = items.into_iter().partition(|&i| {
            self.game
                .world
                .get(i)
                .and_then(|o| o.item.as_ref())
                .is_some_and(|d| d.plot)
        });
        rest.into_iter().chain(plot).collect()
    }

    /// The items of a possessor's item location (its slot +0x18, `GetItemLocation`) in the order the location's iterator
    /// (`ItemIteratorHandle` 0x007641D0, slot +0x5C) walks them, as `ItemLocation::MoveAllItems` (0x00762E90, the walk at
    /// 0x00762F02..0x00762F4B) gathers them before any move. A creature's location is its Inventory (+0x7B0,
    /// `CCCreature::GetItemLocation` 0x006BA800), the party's for a pool member, and the party's its Inventory too
    /// (`CCParty::GetItemLocation` 0x0062EC90): `Inventory::CreateIterator` (0x00740530) yields the Backpack's items, then
    /// the PlotItems', never the Money's copper. A placeable's or a store's (`Store::GetItemLocation` 0x007EB500) is its
    /// one list, walked as it is. What is worn is the Equipment, another location, and is not listed.
    pub(crate) fn location_items(&self, o: u32) -> Vec<u32> {
        let pack = self.held(o, OPTION_BACKPACK);
        if !self.game.world.is_inventory(o) {
            return pack;
        }
        let mut listed = self.backpack_then_plot(pack);
        listed.retain(|&i| {
            crate::game::items::inventory::item(self.game.world, i)
                .is_none_or(|d| InventoryList::of(d) != InventoryList::Money)
        });
        listed
    }

    /// The items with exactly this tag an object holds, for `CountItemsByTag` (0x006A2EA0 to `Backpack::CountByTag`,
    /// which compares the item's tag (+0xB8) with the string by `std::operator==` at 0x00761657: case-sensitive).
    ///
    /// A creature's are its Inventory's (+0x7B0, CALL 0x007615F0 at 0x006A2EB7) and its Equipment's (+0x7A0, at 0x006A2ECC),
    /// each walked by the location's own iterator (`ItemIteratorHandle` 0x007641D0, slot +0x5C). The Inventory's
    /// (`Inventory::CreateIterator` 0x00740530) is made of the Backpack and the PlotItems alone, so a copper item in its
    /// Money is never counted. The Equipment's covers every weapon set (`EquipmentItemIteratorImpl` 0x00797510).
    ///
    /// The party's, a placeable's and a store's are `ItemPossessor::CountItemsByTag` (0x007630D0): the possessor's
    /// location (slot +0x18) counted by `Backpack::CountByTag` (JMP 0x007615F0 at 0x007630EA), 0 for none (0x007630EF). The
    /// party's location is its Inventory (+0x20C), walked by the same iterator as a creature's, so its copper is not
    /// counted either; a placeable's or a store's one list is counted whole.
    pub(crate) fn held_by_tag(&self, o: u32, tag: &str) -> Vec<u32> {
        let inventory = self.game.world.is_inventory(o);
        let mut pack = self.held(o, OPTION_BACKPACK);
        if inventory {
            pack.retain(|&i| {
                crate::game::items::inventory::item(self.game.world, i)
                    .is_none_or(|d| InventoryList::of(d) != InventoryList::Money)
            });
        }
        pack.into_iter()
            .chain(self.held(o, OPTION_EQUIPPED))
            .filter(|i| self.game.world.get(*i).is_some_and(|i| *i.tag == *tag))
            .collect()
    }

    /// The items with a tag an object holds, by `GET_ITEMS_OPTION_*`.
    pub(crate) fn held_by_tag_in(&self, o: u32, tag: &str, option: i32) -> Vec<u32> {
        self.held(o, option)
            .into_iter()
            .filter(|i| self.game.world.get(*i).is_some_and(|i| i.tag.eq_ignore_ascii_case(tag)))
            .collect()
    }

    pub(crate) fn is_placeable(&self, o: u32) -> bool {
        self.game.world.get(o).is_some_and(|o| o.kind == ObjectType::Placeable)
    }

    /// A placeable's items the party's map (+0x434, `PartyData::stored_items`) notes as stored for `owner`.
    pub(crate) fn stored_in(&self, chest: u32, owner: u32) -> Vec<u32> {
        let stored = &self.game.world.party_state.stored_items;
        self.held(chest, OPTION_BACKPACK)
            .into_iter()
            .filter(|i| stored.get(i).is_some_and(|s| s.owner == owner))
            .collect()
    }

    /// Takes `n` of an item from its holder and destroys what was taken (`RemoveItem`, 0x0066C400
    /// and the take 0x00762100: DAOLib dev/script_commands/inventory.md): 0 < n < its stack splits
    /// that many off as a copy (`split_off`, 0x00759740), which is taken (its holder's owner told: INVENTORY_REMOVED of the
    /// copy, as for a whole item, the common "taking" of inventory.md) and destroyed; any other n (-1, 0, -2, its stack or
    /// more) takes the whole item, which leaves its holder (INVENTORY_REMOVED queued) and is destroyed. An infinite item
    /// (+0x650) counts as a stack of 0x7FFFFFFF there (`ItemLocation::Remove` 0x00761A88), so any n above 0 is a copy of n
    /// and the item stays as it is. Nothing for an
    /// item that is made ammunition (item +0x5D0, skipped by the handler before the take: `JNZ` at 0x0066C496). Answers how
    /// many were removed.
    pub(crate) fn remove_item(&mut self, item: u32, n: i32) -> i32 {
        let Some((taken, count)) = self.take_count(item, n) else {
            return 0;
        };
        if let Some(taken) = taken {
            self.game.world.destroy(taken);
        }
        count
    }

    /// `ItemLocation::Remove` (0x007619E0) as [`Self::remove_item`] asks it, without the destroy: 0 < n < the item's stack
    /// (0x7FFFFFFF for an infinite one, 0x00761A88) splits `n` off as a copy (0x00761AAE) and takes the copy, any other n the
    /// whole item; each is taken off its holder ([`Self::take_item`]). Answers the item taken (none where the split made
    /// nothing) and the count removed; None for no item or made ammunition (item +0x5D0).
    pub(crate) fn take_count(&mut self, item: u32, n: i32) -> Option<(Option<u32>, i32)> {
        let (stack, infinite) =
            crate::game::items::inventory::item(self.game.world, item).map(|i| (i.stack, i.props.infinite))?;
        if self.is_made(item) {
            return None;
        }
        if let Removal::Part(n) = Removal::of(stack, infinite, n) {
            // The record's place is the stack's, found before the split (`FindItemLocationOrInvalid`, CALL 0x00761A42).
            let owner = crate::game::items::inventory::item(self.game.world, item).map_or(OBJECT_INVALID, |i| i.owner);
            let set = self.set_of(owner, item);
            let copy = self.split_off(item, n);
            if let Some(copy) = copy {
                // The location's remove callback with the copy and the record's split byte (+0x30, 0x00761AB6; CALL EDX
                // at 0x00761AE4): the equipment's runs no on-unequip, the stack staying worn, only its ammunition step.
                self.equipment_on_item_removed(owner, copy, None, set);
                self.take_item(copy);
            }
            return Some((copy, n));
        }
        self.take_item(item);
        Some((Some(item), stack))
    }

    /// `ScriptBackend::ForScript_RemoveItemsByTag` (0x007621E0): the items of a move (its list at +0x24..+0x28, already
    /// out of their holders), each asked its slot 0x198 with 0 (PUSH 0x0 at 0x00762220, CALL EAX at 0x00762222:
    /// [`Self::for_script_destroy_object`]: out of any holder, its destroy event 0xB queued now), in the move's order;
    /// then the list is cleared (`ECDynArray::Clear` 0x00634F20 at 0x0076222D), which the move's being consumed is here.
    ///
    /// Left: its other caller, `ItemLocation::LoadItemList` (0x007626C0, CALL 0x00762919), hands it the items a loaded
    /// item's add pushed out of its place (`ItemLocation::Add` 0x00762240 pushes only the item it found there). The
    /// loader empties the location first (`DestroyAllItems` 0x00761720 at 0x0076272D) and a save writes each item at a
    /// place of its own, so that move is empty (the test at 0x0076290E) and the call is not reached; the load
    /// ([`crate::game::items::saved::restore_item`]) calls nothing here. The read of `s_default` (0x00762211) is for an index
    /// past the list, which the loop's own test at 0x007621F8 has ruled out.
    pub(crate) fn for_script_remove_items_by_tag(&mut self, moved: Vec<u32>) {
        let now = self.game.world.now;
        for item in moved {
            self.for_script_destroy_object(item, 0, now); // CALL EAX at 0x00762222
        }
    }

    /// A new item made a copy of `source`: `CCItem::CCItem_copy` (0x00756DA0, a new object of its own, its script variables
    /// empty, its stack and `StackingGroupID` the source's) and then `CCItem::CopyFrom` (0x007589D0) with the source and 0, as
    /// both its callers give it (`SplitOff` 0x007597A1 and 0x00759818, `CreateItemsFromTemplate` 0x00759685 and
    /// 0x007596F5), so the script variables are not copied (`CMP [ESP+0x3C], 1` at 0x00758A87 skips
    /// `ScriptVarTable::CopyFrom`). It takes the source's tag, name, resref, plot flag, event script, effects (only those
    /// whose word +0x48, the invalid mark a script's effect-invalidating command sets (0x007A1920), is 0: 0x00758B19),
    /// droppable and stealable, base item, stack, material, the item's other attributes (damaged, newly acquired,
    /// irremovable, indestructible, infinite, ability, value, base cost, trade state, InvSubgroup) and its property lists.
    /// It is held by no one and in no location (+0x4A8 -1 at 0x00758B7F, +0x4E8 0 at 0x00758C28), so the material's setter
    /// (0x00756540 at 0x00758C68) touches no wearer and re-adds it nowhere. Its rune slots are its own, sized by that
    /// setter for the copy (whose variables are empty), its runes none; each property's kept effect and visual are -1
    /// (+0x6B8 and +0x6C8 cleared and refilled for the properties' count, 0x00758EB3..0x00758FA3). The value the setter
    /// counts is overwritten by the source's (+0x5A8 at 0x00758DDC). Nothing of the made-ammunition flag (+0x5D0, the
    /// constructor's false), the wearer's applied stats or the reservations (+0x6EC, the constructor's empty) is copied.
    /// The variation and the heraldry are the source's by the constructor (`CItem::CItem_copy` 0x00A66320), the material
    /// progression (+0x50C), unique (+0x610) and the recipe (+0x670) by `CopyFrom`.
    ///
    /// Left: the on-hit property shown and its power (+0x6D8, +0x6DC) are written by neither the constructor nor
    /// `CopyFrom`, so the exe's copy holds whatever its memory held; here they are the source's.
    pub(crate) fn copy_from(&mut self, source: u32) -> Option<u32> {
        let o = self.game.world.get(source)?;
        let mut data = o.item.clone()?;
        let (tag, resref, script, strings, effects) = (
            o.tag.clone(),
            o.resref.clone(),
            o.script.clone(),
            o.strings.clone(),
            o.effects.valid().cloned().collect::<Vec<_>>(),
        );
        data.owner = OBJECT_INVALID;
        data.made = false;
        data.applied.clear();
        data.reservations.clear();
        data.runes.clear();
        let properties = data.props.properties.len();
        data.props.property_effects = vec![-1; properties];
        data.property_vfx.effects = vec![-1; properties];
        let id = self
            .game
            .world
            .add(ObjectType::Item, &tag, &resref, OBJECT_INVALID, Vec3::ZERO);
        let c = self.game.world.get_mut(id)?;
        c.item = Some(data);
        c.script = script;
        c.strings = strings;
        c.effects = effects.into();
        // `SetItemMaterialType` (0x00758C68): the copy's rune slots sized for it; its cost is the source's after.
        self.fit_runes(id);
        Some(id)
    }

    /// `SetItemMaterialType` (`ForScript_SetItemMaterialType` 0x00756540): on a wearer, the old material's stats off and the new
    /// one's on (`ApplyItemStats` -1 then +1, 0x007565A3, 0x007565D8: the itemstats modifiers alone, the item's own property
    /// effects left as they are); then, when the wearer has an appearance and the item's slot maps to an appearance slot
    /// (`CAppearance::SlotOfInventorySlot` 0x007480D0: inventory slots 0, 1, 2, 4, 5, 6, 7 and 8; any other maps to none), the model's
    /// part reloaded (`0x006C1400`) and `RecheckWeaponsDrawn(1, 1)` (0x00756634).
    pub(crate) fn set_material(&mut self, item: u32, material: i32) {
        let wearer = crate::game::items::item_props::wearer(self.game.world, item);
        if let Some(owner) = wearer {
            self.remove_stat_modifiers(owner, item);
        }
        if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
            i.material = material;
        }
        if let Some(owner) = wearer {
            self.add_stat_modifiers(owner, item);
            // `SlotItemLocation::GetSlotOfItem` (0x007F4EE0): the slot the wearer holds the item in.
            let slot = self
                .game
                .world
                .get(owner)
                .and_then(|o| o.equipped.iter().find(|(_, i)| **i == item))
                .map_or(crate::animation::character::NO_SLOT.into(), |(slot, _)| *slot);
            let appearance_slot = crate::animation::character::slot_of_inventory_slot(slot);
            if usize::from(appearance_slot) < crate::animation::character::APPEARANCE_SLOTS {
                // `CAppearance::SetSlotMaterialType` (0x00747DD0, called at 0x00756615), then `SetAppearance` (0x00756629).
                if let Some(o) = self.game.world.get_mut(owner) {
                    o.creature.slot_looks.set_slot_material_type(appearance_slot, material);
                }
                // `SetAppearance` with the creature's own appearance (all its arguments 0): unchanged.
                crate::game::items::equipment::set_appearance(self, owner, false); // CALL 0x006C1400 at 0x00756629
                // The draws it raises (events 3 and 4) are left on the creature's state, as the load's own call leaves them.
                if let Some(o) = self.game.world.get_mut(owner) {
                    crate::world::creature::drawn_weapons::recheck_instant(o, true);
                }
            }
        }
        // 0x00756540 step 5: the rune slots sized to the new count (runes.rs).
        self.fit_runes(item);
        // The holder's slot 0x28 with the item (0x007566D8).
        self.notify_holder(item);
        // Then the Cost counted again (0x007566DC).
        self.recalculate_cost(item);
    }

    /// The tail of `ForScript_SetItemMaterialType`, `ForScript_SetItemIrremovable` (0x00752BF0), `ForScript_SetItemIndestructible`
    /// (0x00752C30) and `ForScript_SetItemAbilityId` (0x00752D80): the holder's slot 0x28 with the item, called where the holder (+0x4E8) is non-null:
    /// `ListItemLocation::ReAddItem` (0x007CA770) for a list location (a Backpack, the plot items and an ItemRepository share
    /// it), a bare `ret 4` (0x00455850) for an equipment slot and for the base `ItemLocation`. With the global flags or'd
    /// with 0x46 (no events, no alert, no new mark) the item is removed whole (`ItemLocation::Remove` with count -1, the
    /// vtable's slot 2) and added again (`Backpack::AddItem` 0x00761940, 0x007CA7DF), which `FindLocationFor` places.
    pub(crate) fn notify_holder(&mut self, item: u32) {
        let owner = crate::game::items::inventory::item(self.game.world, item).map_or(OBJECT_INVALID, |i| i.owner);
        if owner != OBJECT_INVALID
            && crate::game::items::item_props::wearer(self.game.world, item).is_none()
            && self.game.world.backpack(owner).contains(&item)
        {
            re_add_item(self, item, owner); // 0x007566D8, 0x00752C1E, 0x00752C5E, 0x00752DAE
        }
    }
}

pub(crate) fn item(world: &crate::world::World, id: u32) -> Option<&ItemData> {
    world.get(id)?.item.as_ref()
}

pub(crate) fn item_mut(world: &mut crate::world::World, id: u32) -> Option<&mut ItemData> {
    world.get_mut(id)?.item.as_mut()
}

/// `ListItemLocation::ReAddItem` (0x007CA770): an item of a list location taken out whole (`ItemLocation::Remove` with count -1, the
/// holder's vtable slot 0x8 at 0x007CA7CC) and added again (`Backpack::AddItem` 0x00761940, 0x007CA7DF), which finds it a new place,
/// with the global flags or'd with 0x46 = no events, no alert, no new mark ([`NO_EVENTS`], [`NO_ALERT`], [`NO_NEW_MARK`]) and put
/// back after (0x007CA7ED). The add is the Backpack's, which sets the flags' bit 3 around itself (`OR EAX, 0x8` at 0x0076197E,
/// [`ADD_ITEM_TO`]) and goes to the location's `Add` (0x00762240), so an item that stacks merges onto an entry that takes it.
/// Both moves' records (`ItemMove`) are destroyed unread (0x007CA7D2, 0x007CA7E8) and nothing is answered (`RET 0x4`).
/// The holder's slot 0x28, called by [`Functions::notify_holder`] (0x007566D8, 0x00752C1E, 0x00752C5E, 0x00752DAE).
///
/// Left: `add_item` begins with `Inventory::Add`'s (0x00740950) recipe and copper branches, which `Backpack::AddItem` does not
/// pass through. Neither is reached here: a recipe or copper not plot is never an entry of an Inventory's backpack, because
/// the add that would have put it there consumed it.
pub(crate) fn re_add_item(f: &mut Functions<'_>, item: u32, owner: u32) {
    f.with_flags(NO_EVENTS | NO_ALERT | NO_NEW_MARK, |f| {
        f.take_item(item);
        super::add_item_to(f, item, owner); // 0x007CA7DF
    });
}

/// A list location's MaxItems (+0x28) that sets no limit: the one value `ListItemLocation::CanAdd` exempts (`CMP EAX, -0x1`
/// at 0x007CA8CC), a store's repository's (`Store::ReadFields` 0x007EBDD0).
pub(crate) const NO_ITEM_LIMIT: i32 = -1;

/// Where `ListItemLocation::FindLocationFor` (0x007CA5E0) puts an arriving item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ListPlace {
    /// A stackable item's first entry that `CanStack` (0x00755CB0): the location returned is that entry's own.
    Stack(u32),
    /// Any other item's first entry that `CanMergeWith` (0x00755A70): just before it, in its `StackingGroupID`.
    Before { entry: u32, group: f32 },
    /// No match: at the end (index `GetItemCount`), in the last entry's group plus 1, or 1 in an empty list.
    End { group: f32 },
}

impl ListPlace {
    /// The placement of `ListItemLocation::InsertItem` (0x007CAC30, the list's slot 0x38) for an item newly in `list`: the
    /// array's InsertAt at the place's index (`PUSH EAX` of location word 0 at 0x007CAC3B, then the call 0x007CAC46), just before the
    /// entry it went beside; at the end, where it was put, for none. The count attribute (0x007CAC68) is the list's length.
    pub(crate) fn insert_item(self, list: &mut Vec<u32>, item: u32) {
        let (Self::Stack(beside) | Self::Before { entry: beside, .. }) = self else {
            return;
        };
        let Some(at) = list.iter().position(|&i| i == beside) else {
            return;
        };
        if let Some(from) = list.iter().position(|&i| i == item) {
            list.remove(from);
            list.insert(list.iter().position(|&i| i == beside).unwrap_or(at), item);
        }
    }

    /// The `StackingGroupID` (+0x600) the item takes, the place's second word (the attribute's slot 0x54 called with location
    /// word 1 at 0x007CAC81), for every item put in a list, not only a restored one.
    pub(crate) fn group(self, entry_group: impl FnOnce(u32) -> f32) -> f32 {
        match self {
            Self::Stack(entry) => entry_group(entry),
            Self::Before { group, .. } | Self::End { group } => group,
        }
    }
}

/// Which of an `Inventory`'s three locations holds an item (`Inventory::FindLocationFor` 0x0073F710): a plot item (+0x2C4
/// set, 0x0073F714) the PlotItems (+0x18), else copper (0x0073F739) the Money (+0x28), any other the Backpack (+0x8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InventoryList {
    Backpack,
    PlotItems,
    Money,
}

impl InventoryList {
    pub(crate) fn of(item: &ItemData) -> Self {
        if item.plot {
            Self::PlotItems
        } else if item.base_item == COPPER {
            Self::Money
        } else {
            Self::Backpack
        }
    }
}

/// The entries of one list location (`ListItemLocation`, 0x007CA5E0's `this`) an arriving item is placed among: the backpack's,
/// the plot items' (an `Inventory` keeps them apart, +0x18; copper is the money's) or a repository's, in list order.
pub(crate) struct ListItemLocation<'a> {
    records: ItemRecords<'a>,
    entries: Vec<u32>,
}

impl<'a> ListItemLocation<'a> {
    /// The list of `to` that `item` goes to: in an `Inventory` the location of the item's kind (`Inventory::FindLocationFor`
    /// 0x0073F710), a repository's only list otherwise.
    pub(crate) fn of(records: ItemRecords<'a>, to: u32, item: u32) -> Self {
        let kind = |e: u32| records.item(e).map(InventoryList::of);
        let apart = records.world.is_inventory(to);
        let want = kind(item);
        let entries = records
            .world
            .backpack(to)
            .iter()
            .copied()
            .filter(|&e| !apart || kind(e) == want)
            .collect();
        Self { records, entries }
    }

    /// The list's entries in order, for the merge's walk ([`Functions::merge_onto`]) and a store's walk of a group.
    pub(crate) fn entries(self) -> Vec<u32> {
        self.entries
    }

    /// `ListItemLocation::FindLocationFor` (0x007CA5E0), `this` the list: walking it in order, the first entry that matches
    /// decides. A stackable item (0x00753C60) asks `CanStack` of each with itself as `this` and the entry pushed (0x007CA618,
    /// the call 0x007CA61A), any other asks `CanMergeWith` (0x007CA63C) and takes the entry's `StackingGroupID`; no entry is
    /// skipped, the item's own included. `CanStack` is `this` the arriving item, the entry its argument (0x007CA616 is the item,
    /// 0x007CA615 pushes the entry), so the size-below-maximum test (0x007CA621 on its answer) is the entry's own against its own
    /// maximum (0x00755CB0): a full entry is passed over. A non-stackable item's `CanMergeWith` (0x007CA63C, taken at 0x007CA643)
    /// is asked of every entry just the same.
    pub(crate) fn find_location_for(&self, item: u32) -> ListPlace {
        let r = self.records;
        let group = |e: u32| r.item(e).map_or(0.0, |i| i.props.stacking_group);
        let stacks = r.stacks(item);
        for &e in &self.entries {
            if stacks {
                if r.can_stack(item, e) {
                    return ListPlace::Stack(e);
                }
            } else if r.can_merge_with(item, e) {
                return ListPlace::Before {
                    entry: e,
                    group: group(e),
                };
            }
        }
        ListPlace::End {
            group: self.entries.last().map_or(1.0, |&e| group(e).trunc() + 1.0),
        }
    }
}

impl Functions<'_> {
    /// Whether an item takes a place in the backpack: not a plot item (the `Inventory` keeps those apart,
    /// +0x18) nor copper (the money location, +0x28).
    pub(crate) fn in_backpack(&self, item: u32) -> bool {
        crate::game::items::inventory::item(self.game.world, item).is_some_and(|i| !i.plot && i.base_item != COPPER)
    }

    /// `ItemLocation::FindLocationForOrInvalid` (0x00761340, through the list's `FindLocationFor` 0x007CA5E0,
    /// [`ListItemLocation::find_location_for`], the one search): the stack in `to`'s list an item merges onto, None where the
    /// place is not a stack's. `CanAdd` (0x007CA890) takes the entry at the location its caller gives rather than
    /// walking the list; here the search answers for it, the item's own entry not excluded (an in-pack item answers for itself,
    /// as in `CanAdd`, 0x007CA900).
    pub(crate) fn find_location_for_or_invalid(&self, to: u32, item: u32) -> Option<u32> {
        match ListItemLocation::of(self.records(), to, item).find_location_for(item) {
            ListPlace::Stack(entry) => Some(entry),
            ListPlace::Before { .. } | ListPlace::End { .. } => None,
        }
    }

    /// The destination's `CanAdd` (the wrapper 0x007611A0 over `Backpack::CanAdd` 0x007CA890, under the `Inventory`'s
    /// 0x0073F600): passed by the global flags 0x100 (the wrapper) and 0x10 (the backpack); else, in an `Inventory`, a
    /// plot item or copper is let through (their locations are apart); a stack that merges fits; else the entries must
    /// be under the limit, which a store's repository has none of (-1). A placeable's repository exempts nothing.
    /// `ListItemLocation::CanAdd` (0x007CA890) counts the list's array (+0xC..+0x10) against its MaxItems (+0x28): full
    /// where the count is at or past it and it is not [`NO_ITEM_LIMIT`] (0x007CA8C1-0x007CA8CF), so another negative
    /// limit, as a load may give (0x007CA990), refuses everything but a stack.
    fn can_add(&self, to: u32, item: u32) -> bool {
        if self.game.world.inventory_flags & (NO_CAN_ADD | NO_WRAPPER_CHECK) != 0 {
            return true;
        }
        let max = self.game.world.max_slots(to);
        max == NO_ITEM_LIMIT
            || (self.game.world.is_inventory(to) && !self.in_backpack(item))
            || self.find_location_for_or_invalid(to, item).is_some()
            || (self.game.world.backpack_entries(to) as i32) < max
    }

    /// One item taken off whoever holds it (`ForScript_RemoveItem` 0x00762100 and the holder's `Remove` 0x007619E0): out of
    /// its slot or backpack, UNEQUIP where it was worn, then the owner told ([`Self::tell_owner_removed`]). The item is left
    /// with no holder, for the caller to place or destroy. Answers the holder; nothing is done for an item held by no one.
    pub(crate) fn take_item(&mut self, item: u32) -> u32 {
        if crate::game::items::inventory::item(self.game.world, item).is_none_or(|i| i.owner == OBJECT_INVALID) {
            return OBJECT_INVALID;
        }
        let (from, slot, set) = self.detach(item);
        self.equipment_on_item_removed(from, item, slot, set);
        self.tell_owner_removed(from, item);
        from
    }

    /// The item's engine event 0x10 (`CCItem::EventHandler` 0x00753B10): one of its stack used up, or, where the stack is
    /// below 2, the item's slot 0x198 with 0 (PUSH 0x0 at 0x00753B68, CALL EDX at 0x00753B6C, [`Self::for_script_destroy_object`]): out of its
    /// holder at once, destroyed when its event 0xB is delivered. Setting
    /// the stack (the item's slot 0x1CC, 0x00752BA0) is the store alone: the hook the exe calls after it (CCItem slot 25,
    /// 0x005BDCF0, the same empty function a thread's exit uses) does nothing. Nothing in the exe posts the event; a save's is the only one
    /// ([`crate::world::World::stack_uses_due`]).
    pub(crate) fn consume_one(&mut self, item: u32) {
        let Some(stack) = crate::game::items::inventory::item(self.game.world, item).map(|i| i.stack) else {
            return;
        };
        if stack < 2 {
            let now = self.game.world.now;
            self.for_script_destroy_object(item, 0, now); // CALL EDX at 0x00753B6C
        } else if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
            i.stack = stack - 1;
        }
    }

    /// One item moved into `to` (`MoveItem`, 0x00762C40 over 0x00762990: remove, then add): nothing if the item is
    /// already there; refused if `to` cannot add it (`can_add`; the holder's `CanRemove` lets everything through that
    /// is read). Else it leaves its holder (`take_item`) and goes to `to` (`add_item`), merged onto a stack where one
    /// takes it, INVENTORY_ADDED to `to` after (the ADDED event at the end of the add, 0x00762558). The global flags
    /// say how: 0x2 no events, 0x400 delivered at once, 0x10 and 0x100 no limit, 0x4 no alert (`inventory_flags`).
    ///
    /// `ItemLocation::MoveItemToSlot` (0x00762C40) itself adds three things to `MoveItemTo`, none of them a rule here:
    /// - no item answers the default ItemMove (the jump at 0x00762C95), the first test below;
    /// - the place in the destination is the destination's own (`FindLocationForOrInvalid` 0x00761340, CALL 0x00762CBD),
    ///   which `add_item` asks for;
    /// - after the move, the destination owner's item possessor (`GetItemPossessorById` 0x005D5C20) is called at its
    ///   slot +0x10 with the move (0x00762CFD). That slot is the empty `ret 4` (0x00455850) in the base's table
    ///   (0x00B1C258) and in the creature's (0x00B10334), the placeable's (0x00B1BF30) and the store's (0x00B24184), so
    ///   nothing follows a move. The party overrides none of it either: the functions of `CCParty` that nothing calls
    ///   directly are its table's (0x00B05DBC) `FindItemByTag` 0x0062EC80, `GetOwnerId` 0x00639DA0, `GetItemLocation`
    ///   0x0062EC90, `OnItemAdded` 0x006313A0 and `OnItemRemoved` 0x00631470, its `Clone` and its message handlers,
    ///   and none takes a move, so its slot +0x10 is the base's.
    ///
    /// The move itself runs with the flags' bit 3 ([`ADD_ITEM_TO`]) set (0x00762CA2, put back at 0x00762D1C), which no
    /// rule ported reads.
    pub(crate) fn move_into(&mut self, item: u32, to: u32) -> bool {
        if crate::game::items::inventory::item(self.game.world, item).is_none() {
            return false;
        }
        self.with_flags(ADD_ITEM_TO, |f| f.move_item_to(item, to))
    }

    /// `ItemLocation::MoveItemTo` (0x00762990) into `to`'s inventory, as [`Self::move_into`] calls it (CALL 0x00762CCA)
    /// with an item that exists: whether the move was done.
    fn move_item_to(&mut self, item: u32, to: u32) -> bool {
        // A destination that is not an object ends the move at the default ItemMove, nothing removed (the jump at 0x00762A20).
        if to == OBJECT_INVALID || self.game.world.get(to).is_none() {
            return false;
        }
        // Already in the inventory it goes to (the party's, for any pool member): a move done with nothing moved
        // (0x00762A62). The test is the location, not the holder: an item `to` wears is in its equipment, another location
        // than its backpack (0x00762A2C), and moves.
        let pack = self.game.world.pack_of(to);
        if self.game.world.get(pack).is_some_and(|o| o.inventory.contains(&item)) {
            return true;
        }
        if !self.can_add(to, item) {
            return false;
        }
        self.take_item(item);
        self.add_item(item, to);
        // The move's answer is the add's (`TryAddItem`'s record copied at 0x00762B06): not done where `Add` (0x00762240)
        // refused the rest of an item merged in part, which is then in no holder.
        !crate::game::items::inventory::item(self.game.world, item).is_some_and(|i| i.owner == OBJECT_INVALID)
    }

    /// `body` run with the bits `bits` or'd into the global item flags, which are put back after.
    pub(crate) fn with_flags<R>(&mut self, bits: u32, body: impl FnOnce(&mut Self) -> R) -> R {
        let flags = self.game.world.inventory_flags;
        self.game.world.inventory_flags |= bits;
        let out = body(self);
        self.game.world.inventory_flags = flags;
        out
    }

    /// The add of one item with no holder into `to` (`Inventory::Add` 0x00740950, then `ItemLocation::Add` 0x00762240), in
    /// the exe's order:
    /// 1. an `Inventory` routes first: a recipe is learnt and deleted ([`Self::learn_recipe`]); copper that is not a plot
    ///    item, into the party's inventory, is added whole to the party's money and deleted (0x00740A01-0x00740A56). Neither
    ///    branch reaches the owner: no event, no notice;
    /// 2. the item is merged onto the stacks of its list ([`Self::merge_onto`]). Merged whole, it is destroyed (its slot
    ///    0x198 at 0x00762354 and 0x007624B0) and the owner is told of the stack that took the last of it (0x00762589);
    /// 3. merged in part, the rest is tried again at a place found anew (`TryAddItem` 0x00762010, CALL at 0x007623A4), so
    ///    the room is asked again ([`Self::can_add`]): a list with no room refuses the rest, which is left in no place, and
    ///    the owner is told nothing (the jump to 0x007625AD);
    /// 4. otherwise it is placed where the list's `FindLocationFor` says (`ListItemLocation::InsertItem` 0x007CAC30: before
    ///    the entry it is alike, or at the end), taking that place's stacking group;
    /// 5. the owner is told ([`Self::tell_owner_added`]).
    ///
    /// Answers whether the item is now in the place, itself or in a stack (true); false when it was consumed as money or a
    /// recipe, or its rest refused.
    ///
    /// Of `ItemLocation::Add` not here: the occupant put out of a slot (0x007624EB to 0x00762539) is the equipment's
    /// ([`Self::equip`]); the refused rest pushed on the move's list of items left over (+0x20, `TryAddItem` 0x007620D7) is
    /// the callers' to read; the room asked for a plot item's or copper's rest is the backpack's exemption, their own lists'
    /// limit (+0x28) not being kept.
    pub(crate) fn add_item(&mut self, item: u32, to: u32) -> bool {
        if self.learn_recipe(item, to) || self.add_to_money(item, to) {
            return false;
        }
        self.add_to_location(item, to)
    }

    /// Steps 2 to 5 of [`Self::add_item`] alone: a location's own add (`ItemLocation::Add` 0x00762240, as
    /// `ItemLocation::AddItemFindingPlace` 0x00761940 reaches it), with no `Inventory` routing, so a recipe or copper added
    /// so stays an item. The craft adds its product so (0x0074014F).
    pub(crate) fn add_to_location(&mut self, item: u32, to: u32) -> bool {
        let stack = crate::game::items::inventory::item(self.game.world, item).map_or(0, |i| i.stack);
        if let Some(stack) = self.merge_onto(to, item) {
            self.game.world.destroy(item);
            self.tell_owner_added(to, stack);
            return true;
        }
        let merged_in_part =
            crate::game::items::inventory::item(self.game.world, item).is_some_and(|i| i.stack != stack);
        if merged_in_part && !self.can_add(to, item) {
            return false;
        }
        self.place_in_list(to, item);
        self.tell_owner_added(to, item);
        true
    }

    /// `Inventory::Add`'s money branch (0x00740A01-0x00740A56): copper that is not a plot item (a plot item goes to the plot
    /// items first, the JZ at 0x007409CA, so plot copper stays an item) into the party's inventory raises the party's money by
    /// its stack and is deleted. Whether it was.
    fn add_to_money(&mut self, item: u32, to: u32) -> bool {
        let party = self.game.world.party();
        let Some(stack) = crate::game::items::inventory::item(self.game.world, item)
            .filter(|i| i.base_item == COPPER && !i.plot)
            .map(|i| i.stack)
        else {
            return false;
        };
        if self.game.world.pack_of(to) != party {
            return false;
        }
        self.game.world.purse_add(party, stack);
        self.game.world.destroy(item);
        true
    }

    /// An item put in the list of `to` where the list's `FindLocationFor` places it (`ListItemLocation::InsertItem`
    /// 0x007CAC30: the array's InsertAt at the place's index, then the item's StackingGroupID, +0x600, set to the place's
    /// second word).
    fn place_in_list(&mut self, to: u32, item: u32) {
        let place = ListItemLocation::of(self.records(), to, item).find_location_for(item);
        let held = self.game.world.backpack(to).contains(&item);
        self.place_in(to, item);
        if !held {
            let holder = self.game.world.pack_of(to);
            if let Some(o) = self.game.world.get_mut(holder) {
                place.insert_item(&mut o.inventory, item);
            }
        }
        let group = place
            .group(|e| crate::game::items::inventory::item(self.game.world, e).map_or(0.0, |i| i.props.stacking_group));
        if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
            i.props.stacking_group = group;
        }
    }

    /// `Inventory::Add`'s recipe branch (0x00740950, 0x00740A5E to 0x00740A80; DAOLib dev/ITEMS.md): an item not plot
    /// (+0x2C4 clear: a plot one goes to the plot items first) whose base item (the data tree's `BaseItemID`, +0x4EC,
    /// which the item's registration 0x007546F0 sets from +0x464) is 0x6C, a recipe, is not placed:
    /// `Inventory::LearnRecipe` (0x007408B0) appends its recipe id (+0x670, the data tree's `RecipeID`, which the
    /// template's CraftingRecipeID gives) to the Inventory's list at +0x38
    /// unless the list has it (0x00768B80, the find), then the item is deleted (vtable slot 0 with 1) and the add
    /// answers as copper's does (record +0x1C 0, bytes +0 and +0x30 1); the list's notify is its vtable +0x24. The branch has no owner test (unlike copper's):
    /// a pool member's Inventory is the party's, a creature outside the pool has its own (each object's own list,
    /// [`crate::game::crafting::learn_recipe`]). An `Inventory` is made only for a creature (+0xBF0: 0x006A29A0, 0x006B4070) and the party
    /// (`CCParty` 0x0063A3C0), so a placeable or a store keeps a recipe as an item. The branch makes no call to the
    /// possessor's OnItemAdded (0x00763390, which raises INVENTORY_ADDED) nor to the Backpack (whose owner's OnItemAdded gives the "Items received"
    /// alert), so neither follows, and a stack of recipes is one id. Answers whether the item was taken as a recipe.
    fn learn_recipe(&mut self, item: u32, to: u32) -> bool {
        let Some((base, plot, id)) = crate::game::items::inventory::item(self.game.world, item)
            .map(|i| (i.base_item, i.plot, i.props.crafting_recipe))
        else {
            return false;
        };
        if base != crate::game::crafting::BASE_ITEM_RECIPE || plot || !self.game.world.is_inventory(to) {
            return false;
        }
        let holder = self.game.world.pack_of(to);
        crate::game::crafting::learn_recipe(self.game.world, holder, id);
        self.game.world.destroy(item);
        true
    }
}

#[cfg(test)]
// `ListItemLocation::ReAddItem` (0x007CA770): an item of a list location taken out whole and added again under the flags 0x46.
mod re_add_item_tests {}

#[cfg(test)]
mod tests {}

#[cfg(test)]
/// `ScriptBackend::ForScript_RemoveItemsByTag` (0x007621E0): a move's items each asked their slot 0x198 with 0.
mod remove_items_by_tag_tests {}

/// The party's OnItemRemoved (0x00631470), last of it: the item's ability taken from the pool's members
/// (`RemoveItemAbilityFromMembers` 0x0062FB40), after the INVENTORY_REMOVED events it raises; not for an item with no ability
/// (the compare with 200000 at 0x006314B9). Nothing for an item that was not the party's.
pub(crate) fn forget_party_item_ability(world: &mut crate::world::World, owner: u32, item: u32) {
    if owner == world.party()
        && let Some(o) = world.get(item)
        && let Some(ability) = o.item.as_ref().map(|i| i.ability)
    {
        let tag = o.tag.clone();
        crate::game::party::item_abilities::remove_item_ability_from_members(world, item, ability, &tag); // CALL 0x006314C4
    }
}
