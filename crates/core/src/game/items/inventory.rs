//! An item held: made from its template, put in and taken out of an owner's inventory, stacked, split, moved and
//! destroyed, and an owner's template items loaded. The inventory core is here: the global item flags' bits, the
//! stacking and merging (`CanStack`, `MergeStack`), `CanAdd`, the raisers of INVENTORY_ADDED and INVENTORY_REMOVED,
//! and the one take and the one move (`take_item`, `move_into`) every other path is built on.

use super::equipment::{EQUIP_NO, EQUIP_OK, EQUIP_UNUSABLE};
use super::loot::COPPER;
use super::{
    ADD_ITEM_TO, BITM_BASE, DELIVER_NOW, EVENT_INVENTORY_ADDED, EVENT_INVENTORY_REMOVED, ITEM_PROPERTIES, ItemData,
    MATERIAL_RULES, MATERIAL_TYPES, NO_ALERT, NO_CAN_ADD, NO_EVENTS, NO_MERGE, NO_NEW_MARK, NO_WRAPPER_CHECK,
    OPTION_BACKPACK, OPTION_EQUIPPED, TemplateItem,
};
use crate::gui::GameMode;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Queued, gated};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn item(&self, id: u32) -> Option<&ItemData> {
        self.world.get(id)?.item.as_ref()
    }

    pub(crate) fn item_mut(&mut self, id: u32) -> Option<&mut ItemData> {
        self.world.get_mut(id)?.item.as_mut()
    }

    /// A bitm_base int of an item's base item.
    pub(crate) fn base_column(&self, item: u32, column: &str) -> Option<i32> {
        let base = self.item(item)?.base_item;
        self.data?.m2da_int(BITM_BASE, column, base, "")
    }

    /// bitm_base's StackSize of an item's base item; 0 where it has none.
    pub(crate) fn max_stack(&self, item: u32) -> i32 {
        ItemRecords {
            world: self.world,
            data: self.data,
        }
        .max_stack(item)
    }

    /// Whether an item stacks (`IsStackable`, 0x00753C60, DAOLib dev/script_commands/items.md): not the engine's
    /// made ammunition (item +0x5D0, registered as DefaultAmmo), and its StackSize above 1.
    pub(crate) fn stacks(&self, item: u32) -> bool {
        ItemRecords {
            world: self.world,
            data: self.data,
        }
        .stacks(item)
    }

    /// An item's count where items are counted: its stack for one that stacks, else 1.
    pub(crate) fn count_of(&self, item: u32) -> i32 {
        if self.stacks(item) {
            self.item(item).map_or(0, |i| i.stack)
        } else {
            1
        }
    }

    /// What can hold items (the exe's item possessor, 0x005D5C20: a creature, a placeable, the
    /// party or a store).
    pub(crate) fn possessor(&self, o: u32) -> bool {
        self.world.get(o).is_some_and(|o| {
            matches!(
                o.kind,
                ObjectType::Creature | ObjectType::Placeable | ObjectType::Store | ObjectType::Party
            )
        })
    }

    /// A bitm_base float of an item's base item.
    pub(super) fn base_float(&self, item: u32, column: &str) -> Option<f32> {
        let base = self.item(item)?.base_item;
        self.data?.m2da_float(BITM_BASE, column, base, "")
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
        let t = self.data?.item_template(resref)?;
        // `CCItem::LoadTemplate` (0x00755820) is called with no tag by both its callers (`CreateFromTemplate` 0x00757F0F,
        // `MakeAmmunition` 0x006A0855), so the tag is the template's Tag alone: `CCObject::ReadFields` (0x0069AAD0) assigns
        // only a Tag read non-empty, over the empty string the object was made with (`CCObject::CCObject` 0x00699670), so a
        // template with no Tag makes an item with an empty one.
        let id = self
            .world
            .add(ObjectType::Item, &t.tag, resref, OBJECT_INVALID, Vec3::ZERO);
        let o = self.world.get_mut(id)?;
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

    /// An item's Cost counted again (`CCItem::RecalculateCost`, 0x00755430; DAOLib dev/ITEMS.md "Item value"): its
    /// base cost times the CostMultiplier of the materialrules row its material's `Material` names (the row 1 and the
    /// multiplier 1.0 where the tables give none), truncated; with as many powers as properties, each property's
    /// itemprps `BaseCost` times its power added, then for ammunition (bitm_base `Type` 7) a positive sum cut to 0.33 of
    /// it, at least 1; then the Cost of each rune in its slots. Called at the template load, by a material change and
    /// by a rune's attach and detach (0x007566DC, 0x00759BF3, 0x00759DCE), and by no property command. Nothing where
    /// the host has no tables.
    pub(crate) fn recalculate_cost(&mut self, item: u32) {
        let (Some(data), Some(i)) = (self.data, self.item(item)) else {
            return;
        };
        let row = data.m2da_int(MATERIAL_TYPES, "Material", i.material, "").unwrap_or(1);
        let multiplier = data
            .m2da_float(MATERIAL_RULES, "CostMultiplier", row, "")
            .unwrap_or(1.0);
        let costs: Option<Vec<(i32, i32)>> = (i.props.properties.len() == i.props.powers.len()).then(|| {
            i.props
                .properties
                .iter()
                .zip(&i.props.powers)
                .map(|(&id, &power)| (data.m2da_int(ITEM_PROPERTIES, "BaseCost", id, "").unwrap_or(0), power))
                .collect()
        });
        let ammunition = data.m2da_int(BITM_BASE, "Type", i.base_item, "") == Some(super::equipment::TYPE_AMMO);
        let runes = i
            .runes
            .iter()
            .filter_map(|&r| self.item(r))
            .map(|r| r.value)
            .fold(0, i32::saturating_add);
        let value = cost_of(i.base_cost, f64::from(multiplier), costs.as_deref(), ammunition).saturating_add(runes);
        if let Some(i) = self.item_mut(item) {
            i.value = value;
        }
    }

    /// Puts an item in an object's inventory (the backpack): the party's for a pool member, which then
    /// is the item's owner (the exe's item +0x4A8 names the inventory's owner); the item takes the
    /// object's area and place.
    pub(crate) fn put_in(&mut self, to: u32, item: u32) {
        // The party's OnItemAdded (0x006313A0) gives the pool the item's ability.
        if self.place_in(to, item) && self.world.pack_of(to) == self.world.party() {
            crate::game::party::item_abilities::on_item_added(self.world, item);
        }
    }

    /// [`Self::put_in`]'s placement alone, the pool given no ability: whether the item is new to the inventory.
    fn place_in(&mut self, to: u32, item: u32) -> bool {
        let holder = self.world.pack_of(to);
        // An `Inventory` keeps its backpack, its plot items and its money in three locations and lists them in that order
        // (`Inventory` slot 3 0x00740430, inventory.md), so a backpack item arriving goes before the plot items that are
        // in the one list here, and a restore does not leave them first.
        let at = (self.world.is_inventory(holder) && self.in_backpack(item)).then(|| {
            let held = &self.world.get(holder).map_or(&[][..], |o| &o.inventory[..]);
            held.iter().position(|&i| !self.in_backpack(i)).unwrap_or(held.len())
        });
        let Some(o) = self.world.get_mut(holder) else {
            return false;
        };
        let added = !o.inventory.contains(&item);
        if added {
            o.inventory.insert(at.unwrap_or(o.inventory.len()), item);
        }
        let (area, position) = self
            .world
            .get(to)
            .map_or((OBJECT_INVALID, Vec3::ZERO), |o| (o.area, o.position));
        if let Some(o) = self.world.get_mut(item) {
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
        let owner = self.item(item).map_or(OBJECT_INVALID, |i| i.owner);
        let set = self.set_of(owner, item);
        let mut slot = None;
        if let Some(o) = self.world.get_mut(owner) {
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
        if let Some(i) = self.item_mut(item) {
            i.owner = OBJECT_INVALID;
        }
        (owner, slot, set)
    }

    /// An item taken off whoever holds it (`take_item`: UNEQUIP, INVENTORY_REMOVED) and destroyed (the item's
    /// slot 0x198, which goes through `ForScript_RemoveItem` 0x00762100).
    pub(crate) fn remove_and_destroy(&mut self, item: u32) {
        self.take_item(item);
        self.world.destroy(item);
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
        crate::world::destroy::queue(self.world, item, at); // CALL 0x00696A60 at 0x00752CBB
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
            self.log.push(format!("no item {}", entry.resref));
            return None;
        };
        self.read_entry_fields(item, entry);
        if self.merge_onto_stacks(to, item) {
            self.world.destroy(item);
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
        if let Some(i) = self.item_mut(item) {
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
            .world
            .get(placeable)
            .is_none_or(|o| o.kind != ObjectType::Placeable)
        {
            return;
        }
        for entry in self.data.map_or_else(Vec::new, |d| d.placeable_items(template)) {
            self.add_listed(placeable, &entry);
        }
    }

    /// `LoadItemsFromTemplate`: the creature's equipped items destroyed; with `replace`, its
    /// backpack too and the template's ItemList loaded into it; then each Equip_ItemList entry
    /// made and equipped in its slot and set, into the backpack where the slot does not take it.
    pub(crate) fn load_items_from_template(&mut self, creature: u32, template: &str, replace: bool) {
        let template = template.to_ascii_lowercase();
        let template = template.strip_suffix(".utc").unwrap_or(&template);
        if self.world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
            return;
        }
        let Some(items) = self.data.and_then(|d| d.creature_items(template)) else {
            self.log.push(format!("LoadItemsFromTemplate: no template {template}"));
            return;
        };
        let held: Vec<u32> = self.world.get(creature).map_or_else(Vec::new, |o| {
            o.equipped.values().chain(o.weapon_sets.values()).copied().collect()
        });
        for item in held {
            self.remove_and_destroy(item);
        }
        if replace {
            // For a member of the party the creature's backpack is the party's: the exe destroys the
            // list at creature+0xBF0, which for a pool member is the shared Inventory (DAOLib
            // dev/ITEMS.md:14 with :124 and :222; "Read for DAOParagonEngine #169 (items)").
            let backpack = self.world.backpack(creature).to_vec();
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
                self.log.push(format!("LoadEquipItemList: no item {}", entry.resref));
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
            if let Some(o) = self.world.get_mut(item) {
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
                self.world.register(item);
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
            self.set_object_interactive(target, true);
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
                    if let Some(i) = self.item_mut(item) {
                        i.stack = left;
                    }
                    break;
                }
                if let Some(i) = self.item_mut(item) {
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
        let Some(object) = self.world.get(o) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        if option != OPTION_BACKPACK {
            items.extend(object.equipped.values().chain(object.weapon_sets.values()));
        }
        if option != OPTION_EQUIPPED {
            items.extend(self.world.backpack(o));
        }
        items
    }

    /// A creature's pack in the order the exe's Inventory walks it: the Backpack's items, then the PlotItems' (`Inventory::CreateIterator`
    /// 0x00740530 appends the two lists in that order; `Inventory::RemoveByTag` 0x00740430 walks them in it). An item with the plot
    /// flag is kept in PlotItems, any other in the Backpack (`Inventory::FindLocationFor` 0x0073F710 tests the byte +0x2C4 first), so the
    /// plot items go last, each group in the pack's own order.
    pub(crate) fn backpack_then_plot(&self, items: Vec<u32>) -> Vec<u32> {
        let (plot, rest): (Vec<u32>, Vec<u32>) = items
            .into_iter()
            .partition(|&i| self.world.get(i).and_then(|o| o.item.as_ref()).is_some_and(|d| d.plot));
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
        if !self.world.is_inventory(o) {
            return pack;
        }
        let mut listed = self.backpack_then_plot(pack);
        listed.retain(|&i| {
            self.item(i)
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
        let inventory = self.world.is_inventory(o);
        let mut pack = self.held(o, OPTION_BACKPACK);
        if inventory {
            pack.retain(|&i| {
                self.item(i)
                    .is_none_or(|d| InventoryList::of(d) != InventoryList::Money)
            });
        }
        pack.into_iter()
            .chain(self.held(o, OPTION_EQUIPPED))
            .filter(|i| self.world.get(*i).is_some_and(|i| *i.tag == *tag))
            .collect()
    }

    /// The items with a tag an object holds, by `GET_ITEMS_OPTION_*`.
    pub(crate) fn held_by_tag_in(&self, o: u32, tag: &str, option: i32) -> Vec<u32> {
        self.held(o, option)
            .into_iter()
            .filter(|i| self.world.get(*i).is_some_and(|i| i.tag.eq_ignore_ascii_case(tag)))
            .collect()
    }

    pub(crate) fn is_placeable(&self, o: u32) -> bool {
        self.world.get(o).is_some_and(|o| o.kind == ObjectType::Placeable)
    }

    /// A placeable's items the party's map (+0x434, `PartyData::stored_items`) notes as stored for `owner`.
    pub(crate) fn stored_in(&self, chest: u32, owner: u32) -> Vec<u32> {
        let stored = &self.world.party_state.stored_items;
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
            self.world.destroy(taken);
        }
        count
    }

    /// `ItemLocation::Remove` (0x007619E0) as [`Self::remove_item`] asks it, without the destroy: 0 < n < the item's stack
    /// (0x7FFFFFFF for an infinite one, 0x00761A88) splits `n` off as a copy (0x00761AAE) and takes the copy, any other n the
    /// whole item; each is taken off its holder ([`Self::take_item`]). Answers the item taken (none where the split made
    /// nothing) and the count removed; None for no item or made ammunition (item +0x5D0).
    pub(crate) fn take_count(&mut self, item: u32, n: i32) -> Option<(Option<u32>, i32)> {
        let (stack, infinite) = self.item(item).map(|i| (i.stack, i.props.infinite))?;
        if self.is_made(item) {
            return None;
        }
        // The size `ItemLocation::Remove` compares the count with (0x00761A70 to 0x00761A88).
        let have = if infinite { i32::MAX } else { stack };
        if n > 0 && n < have {
            // The record's place is the stack's, found before the split (`FindItemLocationOrInvalid`, CALL 0x00761A42).
            let owner = self.item(item).map_or(OBJECT_INVALID, |i| i.owner);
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
        let now = self.world.now;
        for item in moved {
            self.for_script_destroy_object(item, 0, now); // CALL EAX at 0x00762222
        }
    }

    /// `n` of an item as an item of its own (`0x00759740`, the copy the holder's `Backpack::Remove` 0x007619E0 splits off
    /// a stack, its only caller 0x00761AAE; DAOLib dev/script_commands/stores.md, "The split"): an item whose infinite
    /// flag (+0x650) is set gives ONE copy of size `n`, not clamped to the base item's StackSize and not chunked, the
    /// original left untouched; otherwise only for 0 < n < the stack a copy is made and the original's stack lowered by
    /// `n`, else None (the caller takes the whole item). The copy is [`Self::copy_from`]'s (0x007589D0, its size then set
    /// to `n`); it is put where the original is, silently, for the caller to move on.
    pub(crate) fn split_off(&mut self, item: u32, n: i32) -> Option<u32> {
        let data = self.item(item)?;
        let (keep, stack, holder) = (data.props.infinite, data.stack, data.owner);
        if !keep && !(0 < n && n < stack) {
            return None;
        }
        let id = self.copy_from(item)?; // 0x007597AE, 0x00759825
        if let Some(c) = self.item_mut(id) {
            c.stack = n;
        }
        if !keep && let Some(i) = self.item_mut(item) {
            i.stack -= n;
        }
        if self.world.get(holder).is_some() {
            self.put_in(holder, id);
        }
        Some(id)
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
        let o = self.world.get(source)?;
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
            .world
            .add(ObjectType::Item, &tag, &resref, OBJECT_INVALID, Vec3::ZERO);
        let c = self.world.get_mut(id)?;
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
        let wearer = self.wearer(item);
        if let Some(owner) = wearer {
            self.remove_stat_modifiers(owner, item);
        }
        if let Some(i) = self.item_mut(item) {
            i.material = material;
        }
        if let Some(owner) = wearer {
            self.add_stat_modifiers(owner, item);
            // `SlotItemLocation::GetSlotOfItem` (0x007F4EE0): the slot the wearer holds the item in.
            let slot = self
                .world
                .get(owner)
                .and_then(|o| o.equipped.iter().find(|(_, i)| **i == item))
                .map_or(crate::animation::character::NO_SLOT.into(), |(slot, _)| *slot);
            let appearance_slot = crate::animation::character::slot_of_inventory_slot(slot);
            if usize::from(appearance_slot) < crate::animation::character::APPEARANCE_SLOTS {
                // `CAppearance::SetSlotMaterialType` (0x00747DD0, called at 0x00756615), then `SetAppearance` (0x00756629).
                if let Some(o) = self.world.get_mut(owner) {
                    o.creature.slot_looks.set_slot_material_type(appearance_slot, material);
                }
                // `SetAppearance` with the creature's own appearance (all its arguments 0): unchanged.
                crate::game::items::equipment::set_appearance(self, owner, false); // CALL 0x006C1400 at 0x00756629
                // The draws it raises (events 3 and 4) are left on the creature's state, as the load's own call leaves them.
                if let Some(o) = self.world.get_mut(owner) {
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
        let owner = self.item(item).map_or(OBJECT_INVALID, |i| i.owner);
        if owner != OBJECT_INVALID && self.wearer(item).is_none() && self.world.backpack(owner).contains(&item) {
            re_add_item(self, item, owner); // 0x007566D8, 0x00752C1E, 0x00752C5E, 0x00752DAE
        }
    }
}

/// The arithmetic of [`Functions::recalculate_cost`] before the runes: `costs` are the (BaseCost, power) of the
/// properties, none where the lists differ in length (the exe then skips the sum and the ammunition cut alike).
fn cost_of(base_cost: i32, multiplier: f64, costs: Option<&[(i32, i32)]>, ammunition: bool) -> i32 {
    let mut value = (f64::from(base_cost) * multiplier) as i32;
    let Some(costs) = costs else { return value };
    for &(base, power) in costs {
        value = value.saturating_add(base.saturating_mul(power));
    }
    if ammunition && value > 0 {
        value = ((f64::from(value) * AMMUNITION_COST_SCALE) as i32).max(1);
    }
    value
}

/// The share of its counted cost an ammunition item (bitm_base `Type` 7) keeps: the double at 0x00B1C4D8, read by the
/// `FMUL`s at 0x00755609 and 0x00755628 of `CCItem::RecalculateCost` (0x00755430).
const AMMUNITION_COST_SCALE: f64 = 0.33;

/// The power read for an index past the end of an item's power list: the arrays' default element,
/// `ECDynArray<Attribute<int>>::s_default` at 0x00C1D204 (read at 0x00755C0B, 0x00755C3F and 0x00755C5F), zero in the image.
const DEFAULT_POWER: i32 = 0;

/// 0x00755A70's property-list test: lists of the same size, each id of `this`'s (`a`, walked at 0x00755BF0) found in `other`'s
/// (`b`, `IndexOf` CALL at 0x00755C15) with the same power; a power past the end of its list reads as the default element.
fn same_properties(a: &crate::game::items::ItemProps, b: &crate::game::items::ItemProps) -> bool {
    let power = |p: &crate::game::items::ItemProps, i: usize| p.powers.get(i).copied().unwrap_or(DEFAULT_POWER); // 0x00755C36
    a.properties.len() == b.properties.len()
        && a.properties.iter().enumerate().all(|(i, id)| {
            b.properties
                .iter()
                .position(|o| o == id)
                .is_some_and(|j| power(a, i) == power(b, j))
        })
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

/// The item records and the base-item table (bitm_base) that the rules over items read: what `CanStack`, `CanMergeWith` and
/// `IsStackable` look at.
#[derive(Clone, Copy)]
pub(crate) struct ItemRecords<'a> {
    pub(crate) world: &'a World,
    pub(crate) data: Option<&'a dyn Data>,
}

impl ItemRecords<'_> {
    fn item(&self, id: u32) -> Option<&ItemData> {
        self.world.get(id)?.item.as_ref()
    }

    /// bitm_base's StackSize of an item's base item; 0 where it has none.
    pub(crate) fn max_stack(&self, item: u32) -> i32 {
        let base = self.item(item).map(|i| i.base_item);
        base.and_then(|base| self.data?.m2da_int(BITM_BASE, "StackSize", base, ""))
            .unwrap_or(0)
    }

    /// Whether an item stacks (`IsStackable`, 0x00753C60): not the engine's made ammunition (item +0x5D0, registered as
    /// DefaultAmmo), and its StackSize above 1.
    pub(crate) fn stacks(&self, item: u32) -> bool {
        self.item(item).is_some_and(|i| !i.made) && self.max_stack(item) > 1
    }

    /// `CCItem::CanStack` (0x00755CB0) on `this` with `arg`: both stack (0x00753C60), `arg`'s size is below its base
    /// item's maximum (0x00753070, table 6's column 0x39974122: that it is `StackSize` is [I]), and `this` finds them
    /// alike (CanMergeWith 0x00755A70, [`Self::can_merge_with`] says on what). It has no test of `this == arg`. `MergeStack`
    /// (0x00755D10, `PUSH ESI` the stack in place, `MOV ECX, EBX` the arriving item), `ItemLocation::Add` (0x00762240),
    /// `FindLocationFor` (0x007CA5E0) and `CanAdd` (0x007CA890) all call it with `this` the arriving item and `arg` the
    /// stack in place.
    pub(crate) fn can_stack(&self, this: u32, arg: u32) -> bool {
        let (onto, item) = (this, arg);
        if !self.stacks(item) || !self.stacks(onto) {
            return false;
        }
        let Some(a) = self.item(item) else {
            return false;
        };
        // `this` asks it of `arg` (`MOV ECX, EBX` this, `PUSH ESI` arg, 0x00755CE8-0x00755CEB).
        self.can_merge_with(this, arg) && a.stack < self.max_stack(item)
    }

    /// `CCItem::CanMergeWith` (0x00755A70, `this` the arriving `item`, the argument `other`): the tag (+0xB8, an ordinal,
    /// case-sensitive wstring compare), MaterialType (+0x4FC), the ability (+0x660), the trade state (+0x5C0), +0x5E0 (damaged),
    /// +0x640 (indestructible), +0x630 (irremovable) and the property lists alike.
    pub(crate) fn can_merge_with(&self, item: u32, other: u32) -> bool {
        let (Some(a), Some(ao), Some(b), Some(bo)) = (
            self.item(item),
            self.world.get(item),
            self.item(other),
            self.world.get(other),
        ) else {
            return false;
        };
        bo.tag == ao.tag
            && b.material == a.material
            && b.ability == a.ability
            && b.trade == a.trade
            && b.damaged == a.damaged
            && b.indestructible == a.indestructible
            && b.irremovable == a.irremovable
            && same_properties(&a.props, &b.props) // this's ids looked up in other's (0x00755C1F)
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
        self.item(item).is_some_and(|i| !i.plot && i.base_item != COPPER)
    }

    /// `ItemLocation::FindLocationForOrInvalid` (0x00761340, through the list's `FindLocationFor` 0x007CA5E0,
    /// [`ListItemLocation::find_location_for`], the one search): the stack in `to`'s list an item merges onto, None where the
    /// place is not a stack's. `CanAdd` (0x007CA890) takes the entry at the location its caller gives rather than
    /// walking the list; here the search answers for it, the item's own entry not excluded (an in-pack item answers for itself,
    /// as in `CanAdd`, 0x007CA900).
    pub(crate) fn find_location_for_or_invalid(&self, to: u32, item: u32) -> Option<u32> {
        match ListItemLocation::of(
            ItemRecords {
                world: self.world,
                data: self.data,
            },
            to,
            item,
        )
        .find_location_for(item)
        {
            ListPlace::Stack(entry) => Some(entry),
            ListPlace::Before { .. } | ListPlace::End { .. } => None,
        }
    }

    fn can_stack(&self, this: u32, arg: u32) -> bool {
        ItemRecords {
            world: self.world,
            data: self.data,
        }
        .can_stack(this, arg)
    }

    /// The merge of `ItemLocation::Add` (0x00762240), each stack of `to`'s backpack in turn through `MergeStack`
    /// (0x00755D10): an infinite stack takes the item whole and stays as it was; one the sum fits takes it whole; any other
    /// is filled to its maximum and the walk goes on with what is left on the item. Answers whether the item is used up;
    /// if not it is placed with what is left.
    pub(crate) fn merge_onto_stacks(&mut self, to: u32, item: u32) -> bool {
        self.merge_onto(to, item).is_some()
    }

    /// [`Self::merge_onto_stacks`]'s walk, answering the stack that took the last of the item (the move's item, +0x1C, set
    /// to it at 0x00762356 and 0x007624B2), none where the item is not used up.
    fn merge_onto(&mut self, to: u32, item: u32) -> Option<u32> {
        // Flag bit 0 (`g_inventoryFlags & 1`, 0x0076231D) skips every merge: straight to placement.
        if self.world.inventory_flags & NO_MERGE != 0 {
            return None;
        }
        // The walk is the location's own iterator (`ItemIteratorHandle` 0x007641D0 on `this` at 0x007623F9): in an `Inventory`
        // the list of the item's kind alone (`Inventory::FindLocationFor` 0x0073F710 picks the location `Add` runs on), so an
        // item never merges onto a plot item's stack, nor a plot item onto a backpack one's.
        let entries = ListItemLocation::of(
            ItemRecords {
                world: self.world,
                data: self.data,
            },
            to,
            item,
        )
        .entries;
        for onto in entries {
            // `Add`'s walk of the location's iterator skips the stack whose index is the item's own slot attribute
            // (+4, 0x00762240's loop): an item already in the list is never merged onto itself. `CanStack`
            // (0x00755CB0) has no such test, so it is here, where the exe has it; the item is its own cell.
            // `Add` (0x00762476..0x00762478) and `MergeStack` (0x00755D1C..0x00755D1F) alike call `CanStack` on the
            // arriving item with the stack in place pushed: the size below its maximum is the stack's, so a full stack
            // is passed over and a full arriving item still merges onto one with room.
            if onto == item || !self.can_stack(item, onto) {
                continue;
            }
            let (Some(there), Some(arriving)) = (self.item(onto), self.item(item)) else {
                continue;
            };
            if there.props.infinite {
                return Some(onto);
            }
            let most = self.max_stack(onto);
            let sum = there.stack + arriving.stack;
            if let Some(i) = self.item_mut(onto) {
                i.stack = sum.min(most);
            }
            if sum <= most {
                return Some(onto);
            }
            if let Some(i) = self.item_mut(item) {
                i.stack = sum - most;
            }
        }
        None
    }

    /// The destination's `CanAdd` (the wrapper 0x007611A0 over `Backpack::CanAdd` 0x007CA890, under the `Inventory`'s
    /// 0x0073F600): passed by the global flags 0x100 (the wrapper) and 0x10 (the backpack); else, in an `Inventory`, a
    /// plot item or copper is let through (their locations are apart); a stack that merges fits; else the entries must
    /// be under the limit, which a store's repository has none of (-1). A placeable's repository exempts nothing.
    /// `ListItemLocation::CanAdd` (0x007CA890) counts the list's array (+0xC..+0x10) against its MaxItems (+0x28): full
    /// where the count is at or past it and it is not [`NO_ITEM_LIMIT`] (0x007CA8C1-0x007CA8CF), so another negative
    /// limit, as a load may give (0x007CA990), refuses everything but a stack.
    fn can_add(&self, to: u32, item: u32) -> bool {
        if self.world.inventory_flags & (NO_CAN_ADD | NO_WRAPPER_CHECK) != 0 {
            return true;
        }
        let max = self.world.max_slots(to);
        max == NO_ITEM_LIMIT
            || (self.world.is_inventory(to) && !self.in_backpack(item))
            || self.find_location_for_or_invalid(to, item).is_some()
            || (self.world.backpack_entries(to) as i32) < max
    }

    /// INVENTORY_ADDED or INVENTORY_REMOVED to an inventory's owner, as `RaiseItemAdded` 0x00763100 and
    /// `RaiseItemRemoved` 0x00763240 raise them: none under the global flag 0x2, for made ammunition (item +0x5D0,
    /// DefaultAmmo), or to an owner that has switched the event off (the gate 0x00698490); object 0 the item, int 0 1
    /// where the flag 0x400 delivers it at once (as the engine's `DeliverNow`, 0x0064AD80, does) and 0 where it is
    /// queued. The queued one goes through `AIMaster::AddEventDeltaTime(0, 0, owner, owner, 10)` (0x007631EC for ADDED),
    /// due now but delivered only by `AIMaster::Update`'s drain, so it waits while the world is held
    /// ([`World::queue_delayed`](crate::world::World::queue_delayed)). REMOVED also writes bit 5 of the global flags into
    /// the event's flag 0 (`SetFlag(0, flags >> 5 & 1)`, 0x00763301..0x00763311); [`EventData`] has no flag list, so the
    /// event made here does not carry it.
    pub(crate) fn inventory_event(&mut self, kind: i32, owner: u32, item: u32) {
        let flags = self.world.inventory_flags;
        if flags & NO_EVENTS != 0 || self.is_made(item) {
            return;
        }
        // `CCCreature::OnItemRemoved` (0x006A2FA0) and the possessor's slot 7 for an add (0x006A2EE0) switch the event off
        // for a creature outside the party.
        let told = if kind == EVENT_INVENTORY_REMOVED {
            crate::world::creature::item_events::raises_item_removed(self.world, owner)
        } else {
            crate::world::creature::item_events::raises_item_added(self.world, owner)
        };
        if !told {
            return;
        }
        let now = flags & DELIVER_NOW != 0;
        for owner in self.world.inventory_recipients(owner) {
            if self.world.get(owner).is_none() || gated(self.world, owner, kind) {
                continue;
            }
            let mut e = EventData::new(kind);
            e.creator = owner;
            e.target = owner;
            e.objects = vec![item];
            e.ints = vec![i32::from(now)];
            if now {
                if let Err(error) = self.run_on_object(owner, e) {
                    self.log.push(format!("event {kind} of {owner}: {error}"));
                }
            } else {
                let at = self.world.now;
                self.world.queue_delayed(Queued {
                    at,
                    event: e,
                    script: None,
                });
            }
        }
    }

    /// One item taken off whoever holds it (`ForScript_RemoveItem` 0x00762100 and the holder's `Remove` 0x007619E0):
    /// out of its slot or backpack, UNEQUIP where it was worn, INVENTORY_REMOVED to the holder's owner, then, from a
    /// placeable, `CCPlaceable::OnItemRemoved` (0x0074FC60): the party forgets the item as stored (`ForgetStoredItem`
    /// 0x00636250, so a restore's move out of the chest ends its entry) and the emptied-container check. The item is left with no
    /// holder, for the caller to place or destroy. Answers the holder; nothing is done for an item held by no one.
    pub(crate) fn take_item(&mut self, item: u32) -> u32 {
        if self.item(item).is_none_or(|i| i.owner == OBJECT_INVALID) {
            return OBJECT_INVALID;
        }
        let (from, slot, set) = self.detach(item);
        self.equipment_on_item_removed(from, item, slot, set);
        self.inventory_event(EVENT_INVENTORY_REMOVED, from, item);
        // The party's OnItemRemoved (0x00631470) raises the events first (CALL 0x006314A9) and only then takes the ability
        // from the members, so a REMOVED handler run at once still sees it.
        forget_party_item_ability(self.world, from, item); // CALL 0x006314C4
        if self.world.get(from).is_some_and(|o| o.kind == ObjectType::Placeable) {
            crate::game::party::stored_items::forget_stored_item(self.world, item);
        }
        self.emptied(from);
        from
    }

    /// The item's engine event 0x10 (`CCItem::EventHandler` 0x00753B10): one of its stack used up, or, where the stack is
    /// below 2, the item's slot 0x198 with 0 (PUSH 0x0 at 0x00753B68, CALL EDX at 0x00753B6C, [`Self::for_script_destroy_object`]): out of its
    /// holder at once, destroyed when its event 0xB is delivered. Setting
    /// the stack (the item's slot 0x1CC, 0x00752BA0) is the store alone: the hook the exe calls after it (CCItem slot 25,
    /// 0x005BDCF0, the same empty function a thread's exit uses) does nothing. Nothing in the exe posts the event; a save's is the only one
    /// ([`crate::world::World::stack_uses_due`]).
    pub(crate) fn consume_one(&mut self, item: u32) {
        let Some(stack) = self.item(item).map(|i| i.stack) else {
            return;
        };
        if stack < 2 {
            let now = self.world.now;
            self.for_script_destroy_object(item, 0, now); // CALL EDX at 0x00753B6C
        } else if let Some(i) = self.item_mut(item) {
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
        if self.item(item).is_none() {
            return false;
        }
        self.with_flags(ADD_ITEM_TO, |f| f.move_item_to(item, to))
    }

    /// `ItemLocation::MoveItemTo` (0x00762990) into `to`'s inventory, as [`Self::move_into`] calls it (CALL 0x00762CCA)
    /// with an item that exists: whether the move was done.
    fn move_item_to(&mut self, item: u32, to: u32) -> bool {
        // A destination that is not an object ends the move at the default ItemMove, nothing removed (the jump at 0x00762A20).
        if to == OBJECT_INVALID || self.world.get(to).is_none() {
            return false;
        }
        // Already in the inventory it goes to (the party's, for any pool member): a move done with nothing moved
        // (0x00762A62). The test is the location, not the holder: an item `to` wears is in its equipment, another location
        // than its backpack (0x00762A2C), and moves.
        let pack = self.world.pack_of(to);
        if self.world.get(pack).is_some_and(|o| o.inventory.contains(&item)) {
            return true;
        }
        if !self.can_add(to, item) {
            return false;
        }
        self.take_item(item);
        self.add_item(item, to);
        // The move's answer is the add's (`TryAddItem`'s record copied at 0x00762B06): not done where `Add` (0x00762240)
        // refused the rest of an item merged in part, which is then in no holder.
        !self.item(item).is_some_and(|i| i.owner == OBJECT_INVALID)
    }

    /// `body` run with the bits `bits` or'd into the global item flags, which are put back after.
    pub(crate) fn with_flags<R>(&mut self, bits: u32, body: impl FnOnce(&mut Self) -> R) -> R {
        let flags = self.world.inventory_flags;
        self.world.inventory_flags |= bits;
        let out = body(self);
        self.world.inventory_flags = flags;
        out
    }

    /// The add of one item with no holder into `to` (`Inventory::Add` 0x00740950 and `Backpack::Add` 0x00762240):
    /// copper into the party's Inventory (the party object's, or a pool member's, which is the same) is added whole to
    /// the party's purse and the item deleted, with no INVENTORY_ADDED (the branch 0x00740A01-0x00740A56 makes no call
    /// to 0x00763390, ItemPossessor::OnItemAdded, which raises it; DAOLib dev/ITEMS.md,
    /// "Copper made by it"; the absence of the raise is [I]); an item merging whole onto stacks is gone the same way,
    /// the owner's OnItemAdded told of the stack that took the last of it (0x00762589: the event's item, the party's
    /// newly-acquired mark and ability are that stack's; what does not fit is placed, unless the list has no room for one
    /// more entry: the rest is then refused, left in no holder, and the owner told nothing); a recipe into an Inventory is
    /// learnt and deleted (`learn_recipe`); else it is placed, the event raised. Answers whether an item was placed or
    /// merged (true), false when it was consumed as money or a recipe, or its rest refused.
    ///
    /// Of `ItemLocation::Add` not here: the occupant put out of a slot (0x007624EB to 0x00762539) is the equipment's
    /// (`Self::displace`), a list inserts; the refused rest is also pushed on the move's list of items left over (+0x20,
    /// `TryAddItem` 0x007620D7), which is the callers' to read; the room asked for a plot item's or copper's rest is the
    /// backpack's exemption (`Self::can_add`), their own lists' limit (+0x28) not being kept.
    pub(crate) fn add_item(&mut self, item: u32, to: u32) -> bool {
        if self.learn_recipe(item, to) {
            return false;
        }
        let stack = self.item(item).map_or(0, |i| i.stack);
        // A plot item (+0x2C4 set, the JZ at 0x007409CA not taken) is added through the PlotItems (Inventory +0x18, its slot 4
        // as the Backpack's) before the copper test, so plot copper is kept as an item, not put in the purse.
        let copper = self.item(item).is_some_and(|i| i.base_item == COPPER && !i.plot);
        let party = self.world.party();
        if copper && self.world.pack_of(to) == party {
            self.world.purse_add(party, stack);
            self.world.destroy(item);
            return false;
        }
        let merged = self.merge_onto(to, item);
        let consumed = merged.is_some();
        // What is left of an item merged in part goes back through `TryAddItem` (0x00762010, the CALL at 0x007623A4 with the
        // place found anew at 0x00762379, never the filled stack's own: `ListItemLocation::SameKey` 0x007CA5C0 at 0x0076238B),
        // whose `CanAddChecked` (0x007611A0) is asked again, now with no stack to take it: a list with no room refuses the
        // rest, and the add answers that refusal (the jump to 0x007625AD) without reaching its tail, the owner told nothing.
        let merged_in_part = !consumed && self.item(item).is_some_and(|i| i.stack != stack);
        if merged_in_part && !self.can_add(to, item) {
            return false;
        }
        // What the owner's OnItemAdded is told of (the move's item, pushed at 0x00762589): the item placed, or the stack
        // that took the last of an item merged whole, which is destroyed before the owner is told (its slot 0x198 at
        // 0x00762354 and 0x007624B0).
        let told = merged.unwrap_or(item);
        if consumed {
            self.world.destroy(item);
        }
        let mut placed = false;
        if !consumed {
            // Placed at `FindLocationFor`'s index through the list's slot 0x38 (`ListItemLocation::InsertItem` 0x007CAC30: the
            // array's InsertAt at the location's index, then the item's StackingGroupID, +0x600, set to the location's second word).
            let place = ListItemLocation::of(
                ItemRecords {
                    world: self.world,
                    data: self.data,
                },
                to,
                item,
            )
            .find_location_for(item);
            let held = self.world.backpack(to).contains(&item);
            placed = self.place_in(to, item);
            if !held {
                let holder = self.world.pack_of(to);
                if let Some(o) = self.world.get_mut(holder) {
                    place.insert_item(&mut o.inventory, item);
                }
            }
            let group = place.group(|e| self.item(e).map_or(0.0, |i| i.props.stacking_group));
            if let Some(i) = self.item_mut(item) {
                i.props.stacking_group = group;
            }
        }
        self.inventory_event(EVENT_INVENTORY_ADDED, to, told);
        // `CCParty`'s OnItemAdded, after the party's own raise (CALL 0x006313AA): the backpack's entries (0x00761220) not
        // below its limit (+0x28, the JL at 0x006313D8) mark the pack full (0x006313DA), whatever the global flags.
        if self.world.pack_of(to) == party && self.world.backpack_entries(party) as i32 >= self.world.max_slots(party) {
            self.world.party_state.inventory_full = true;
        }
        self.placeable_on_item_added(to);
        // The party's OnItemAdded marks the item it is told of newly acquired unless the flags hold 0x40 (the JNZ at
        // 0x00631435, the item's +0x620 set at 0x00631448): the item placed, or the stack a merged one went onto.
        if self.world.inventory_flags & NO_NEW_MARK == 0
            && self.world.pack_of(to) == party
            && let Some(i) = self.item_mut(told)
        {
            i.newly_acquired = true;
        }
        // Into the party's inventory (a pool member's, which is the party's): `CCParty`'s OnItemAdded (0x006313A0, its
        // possessor's slot 7; DAOLib dev/ITEMS.md) raises the "Items received" alert after INVENTORY_ADDED unless the
        // global flags hold 0x2 or 0x4 (the 0x4 test inside the 0x2 branch, 0x006313E8), and 0x00629620 makes it only
        // outside the loading mode (GM_LOADING 9) and when none is up (0x00628500(3)). A merge onto a stack goes
        // through the same slot (`ItemLocation::Add`'s tail 0x00762558, reached from both merges).
        if self.world.inventory_flags & (NO_EVENTS | NO_ALERT) == 0
            && self.world.pack_of(to) == party
            && self.world.game_mode_controller.mode() != GameMode::Loading
        {
            self.world.interface.items_alert = true;
        }
        // Last, the party's OnItemAdded gives the pool the item's ability (`AddItemAbilityToMembers`, CALL 0x00631460, after
        // the events, the alert and the newly-acquired mark): an INVENTORY_ADDED delivered at once runs before the pool has
        // it, and the controlled creature's INVENTORY_ADDED is queued before its ABILITY_ACQUIRED. For a merged item it is
        // the stack's ability that is given, which the pool has unless the hero has no source of it for the stack's tag.
        if (placed || consumed) && self.world.pack_of(to) == party {
            crate::game::party::item_abilities::on_item_added(self.world, told);
        }
        true
    }

    /// `Inventory::Add`'s recipe branch (0x00740950, 0x00740A5E to 0x00740A80; DAOLib dev/ITEMS.md): an item not plot
    /// (+0x2C4 clear: a plot one goes to the plot items first) whose base item (the data tree's `BaseItemID`, +0x4EC,
    /// which the item's registration 0x007546F0 sets from +0x464) is 0x6C, a recipe, is not placed:
    /// `Inventory::LearnRecipe` (0x007408B0) appends its recipe id (+0x670, the data tree's `RecipeID`, which the
    /// template's CraftingRecipeID gives) to the Inventory's list at +0x38
    /// unless the list has it (0x00768B80, the find), then the item is deleted (vtable slot 0 with 1) and the add
    /// answers as copper's does (record +0x1C 0, bytes +0 and +0x30 1); the list's notify is its vtable +0x24. The branch has no owner test (unlike copper's):
    /// a pool member's Inventory is the party's (`World::recipes`), a creature outside the pool has its own
    /// (`Object::recipes`). An `Inventory` is made only for a creature (+0xBF0: 0x006A29A0, 0x006B4070) and the party
    /// (`CCParty` 0x0063A3C0), so a placeable or a store keeps a recipe as an item. The branch makes no call to the
    /// possessor's OnItemAdded (0x00763390, which raises INVENTORY_ADDED) nor to the Backpack (whose owner's OnItemAdded gives the "Items received"
    /// alert), so neither follows, and a stack of recipes is one id. Answers whether the item was taken as a recipe.
    fn learn_recipe(&mut self, item: u32, to: u32) -> bool {
        let Some((base, plot, id)) = self.item(item).map(|i| (i.base_item, i.plot, i.props.crafting_recipe)) else {
            return false;
        };
        if base != crate::game::crafting::BASE_ITEM_RECIPE || plot || !self.world.is_inventory(to) {
            return false;
        }
        let holder = self.world.pack_of(to);
        let list = if holder == self.world.party() {
            Some(&mut self.world.recipes)
        } else {
            self.world.get_mut(holder).map(|o| &mut o.recipes)
        };
        if let Some(list) = list
            && !list.contains(&id)
        {
            list.push(id);
        }
        self.world.destroy(item);
        true
    }
}

#[cfg(test)]
mod cost_tests {
    use super::cost_of;

    #[test]
    fn a_cost_follows_the_exes_arithmetic() {
        // DAOLib dev/ITEMS.md's check: Cost 3000, Drakeskin x18, one property of BaseCost 2500 at power 5.
        assert_eq!(cost_of(3000, 18.0, Some(&[(2500, 5)]), false), 66500);
        // 34 arrows in a save: 4000 x 0.33 = 1320; the stack is no factor. A cheap arrow is worth at least 1.
        assert_eq!(cost_of(0, 1.0, Some(&[(4000, 1)]), true), 1320);
        assert_eq!(cost_of(1, 1.0, Some(&[]), true), 1);
        assert_eq!(cost_of(0, 1.0, Some(&[]), true), 0);
        // Lists of different lengths: the cost and the material alone.
        assert_eq!(cost_of(10, 2.0, None, true), 20);
    }
}

#[cfg(test)]
mod recalculate_cost_tests {
    use super::*;
    use crate::game::items::ItemTemplate;
    use crate::game::items::equipment::TYPE_AMMO;
    use std::collections::HashMap;

    /// Fixture: a base item of bitm_base Type 7, ammunition.
    const ARROWS: i32 = 27;
    /// Fixture: a base item of a melee weapon's Type.
    const SWORD: i32 = 2;
    /// Fixture: a material type.
    const MATERIAL: i32 = 60;
    /// Fixture: a property id with a BaseCost.
    const PROP_A: i32 = 4;
    /// Fixture: a property id without one.
    const PROP_B: i32 = 9;

    #[derive(Default)]
    struct Tables {
        ints: HashMap<(i32, &'static str, i32), i32>,
        floats: HashMap<(i32, &'static str, i32), f32>,
    }

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            self.ints
                .iter()
                .find(|((t, c, r), _)| *t == table && c.eq_ignore_ascii_case(column) && *r == row)
                .map(|(_, v)| *v)
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            self.floats
                .iter()
                .find(|((t, c, r), _)| *t == table && c.eq_ignore_ascii_case(column) && *r == row)
                .map(|(_, v)| *v)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    impl Tables {
        /// bitm_base Types for the arrows (ammunition) and the sword (a melee weapon, 2); itemprps BaseCost 20 for
        /// PROP_A and none for PROP_B.
        fn new() -> Self {
            let mut t = Tables::default();
            t.ints.insert((BITM_BASE, "Type", ARROWS), TYPE_AMMO);
            t.ints.insert((BITM_BASE, "Type", SWORD), 2);
            t.ints.insert((ITEM_PROPERTIES, "BaseCost", PROP_A), 20);
            t
        }
    }

    struct Spec<'a> {
        base: i32,
        cost: i32,
        properties: &'a [i32],
        powers: &'a [i32],
        runes: &'a [u32],
    }

    impl Default for Spec<'_> {
        fn default() -> Self {
            Spec {
                base: SWORD,
                cost: 0,
                properties: &[],
                powers: &[],
                runes: &[],
            }
        }
    }

    fn add_item(w: &mut World, s: &Spec<'_>) -> u32 {
        let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.base_item = s.base;
        data.base_cost = s.cost;
        data.material = MATERIAL;
        data.props.properties = s.properties.to_vec();
        data.props.powers = s.powers.to_vec();
        data.runes = s.runes.to_vec();
        w.get_mut(id).unwrap().item = Some(data);
        id
    }

    /// The item's Cost after `recalculate_cost`.
    fn cost(w: &mut World, data: &Tables, item: u32) -> i32 {
        let mut f = Functions::new(w);
        f.data = Some(data);
        f.recalculate_cost(item);
        f.item(item).unwrap().value
    }

    fn cost_of_spec(data: &Tables, s: &Spec<'_>) -> i32 {
        let mut w = World::default();
        let item = add_item(&mut w, s);
        cost(&mut w, data, item)
    }

    /// The base cost times the materialrules CostMultiplier of the row materialtypes' Material names, truncated
    /// (0x007554AC-0x007554D1).
    #[test]
    fn a_cost_is_the_base_cost_times_the_materials_multiplier_truncated() {
        let mut data = Tables::new();
        data.ints.insert((MATERIAL_TYPES, "Material", MATERIAL), 5);
        data.floats.insert((MATERIAL_RULES, "CostMultiplier", 5), 2.5);
        data.floats.insert((MATERIAL_RULES, "CostMultiplier", 1), 7.0);
        let s = Spec {
            cost: 101,
            ..Spec::default()
        };
        assert_eq!(cost_of_spec(&data, &s), 252);
    }

    /// No Material for the material: materialrules row 1 (0x00755443); no CostMultiplier: 1.0 (0x00755433).
    #[test]
    fn a_missing_material_reads_row_1_and_a_missing_multiplier_reads_1() {
        let mut data = Tables::new();
        data.floats.insert((MATERIAL_RULES, "CostMultiplier", 1), 3.0);
        let s = Spec {
            cost: 10,
            ..Spec::default()
        };
        assert_eq!(cost_of_spec(&data, &s), 30);
        let data = Tables::new();
        assert_eq!(cost_of_spec(&data, &s), 10);
    }

    /// With as many powers as properties, each property's itemprps BaseCost times its power is added; one with no
    /// BaseCost adds nothing (0x0075552C-0x007555D5).
    #[test]
    fn each_propertys_base_cost_times_its_power_is_added() {
        let data = Tables::new();
        let s = Spec {
            cost: 10,
            properties: &[PROP_A, PROP_B, PROP_A],
            powers: &[3, 5, 2],
            ..Spec::default()
        };
        assert_eq!(cost_of_spec(&data, &s), 10 + 20 * 3 + 20 * 2);
    }

    /// Lists of different lengths: no property is counted and ammunition is not cut (0x00755526 to 0x00755644).
    #[test]
    fn lists_of_different_lengths_skip_the_properties_and_the_ammunition_cut() {
        let data = Tables::new();
        let s = Spec {
            base: ARROWS,
            cost: 100,
            properties: &[PROP_A],
            powers: &[],
            ..Spec::default()
        };
        assert_eq!(cost_of_spec(&data, &s), 100);
    }

    /// Ammunition with a positive sum keeps 0.33 of it, truncated, at least 1 (0x007555E3-0x00755642).
    #[test]
    fn ammunition_keeps_a_third_of_a_positive_sum_at_least_1() {
        let data = Tables::new();
        let arrows = |cost, properties: &'static [i32], powers: &'static [i32]| Spec {
            base: ARROWS,
            cost,
            properties,
            powers,
            ..Spec::default()
        };
        assert_eq!(cost_of_spec(&data, &arrows(100, &[], &[])), 33);
        assert_eq!(cost_of_spec(&data, &arrows(80, &[PROP_A], &[1])), 33);
        assert_eq!(cost_of_spec(&data, &arrows(2, &[], &[])), 1);
    }

    /// An ammunition sum of 0 or less is kept as it is (`JLE` at 0x007555F8).
    #[test]
    fn ammunition_with_no_positive_sum_is_not_cut() {
        let data = Tables::new();
        for cost in [0, -9] {
            let s = Spec {
                base: ARROWS,
                cost,
                ..Spec::default()
            };
            assert_eq!(cost_of_spec(&data, &s), cost);
        }
    }

    /// An item not of Type 7 keeps its whole sum (`JNZ` at 0x007555ED).
    #[test]
    fn an_item_not_ammunition_is_not_cut() {
        let data = Tables::new();
        let s = Spec {
            cost: 100,
            ..Spec::default()
        };
        assert_eq!(cost_of_spec(&data, &s), 100);
    }

    /// Each rune in a slot adds its own Cost; an empty slot (-1) and a rune that no longer exists add nothing
    /// (0x0075568F, 0x007556A2).
    #[test]
    fn each_existing_runes_cost_is_added() {
        let data = Tables::new();
        let mut w = World::default();
        let rune = add_item(&mut w, &Spec::default());
        w.get_mut(rune).unwrap().item.as_mut().unwrap().value = 7;
        let gone = add_item(&mut w, &Spec::default());
        w.get_mut(gone).unwrap().item.as_mut().unwrap().value = 1000;
        w.destroy(gone);
        let item = add_item(
            &mut w,
            &Spec {
                cost: 10,
                runes: &[OBJECT_INVALID, rune, gone],
                ..Spec::default()
            },
        );
        assert_eq!(cost(&mut w, &data, item), 17);
    }

    /// The runes are added after the ammunition cut, so they are not cut (0x00755644 after 0x00755642).
    #[test]
    fn a_runes_cost_is_added_after_the_ammunition_cut() {
        let data = Tables::new();
        let mut w = World::default();
        let rune = add_item(&mut w, &Spec::default());
        w.get_mut(rune).unwrap().item.as_mut().unwrap().value = 50;
        let item = add_item(
            &mut w,
            &Spec {
                base: ARROWS,
                cost: 100,
                runes: &[rune],
                ..Spec::default()
            },
        );
        assert_eq!(cost(&mut w, &data, item), 33 + 50);
    }

    /// Lists of different lengths skip the properties and the cut, not the runes (`JNZ` at 0x00755526 lands on the
    /// runes' loop at 0x00755644).
    #[test]
    fn a_runes_cost_is_added_where_the_lists_differ_in_length() {
        let data = Tables::new();
        let mut w = World::default();
        let rune = add_item(&mut w, &Spec::default());
        w.get_mut(rune).unwrap().item.as_mut().unwrap().value = 50;
        let item = add_item(
            &mut w,
            &Spec {
                base: ARROWS,
                cost: 100,
                properties: &[PROP_A],
                powers: &[],
                runes: &[rune],
            },
        );
        assert_eq!(cost(&mut w, &data, item), 100 + 50);
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;
    use crate::game::items::ItemTemplate;

    /// Fixture: one property id.
    const PROP_A: i32 = 4;
    /// Fixture: another property id.
    const PROP_B: i32 = 9;
    /// Fixture: a property's power.
    const POWER: i32 = 3;
    /// Fixture: a base item that stacks.
    const STACKING: i32 = 2;
    /// Fixture: `STACKING`'s bitm_base StackSize.
    const STACK_SIZE: i32 = 99;

    /// bitm_base where `STACKING` alone stacks.
    struct Stacks;

    impl Data for Stacks {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == BITM_BASE && column.eq_ignore_ascii_case("StackSize")).then_some(if row == STACKING {
                STACK_SIZE
            } else {
                1
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A world with two items alike from the same template, both tagged "gem": (world, this, other).
    fn pair() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let [a, b] = [0; 2].map(|_| {
            let i = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
            w.get_mut(i).unwrap().item = Some(ItemData::of(&ItemTemplate::default()));
            i
        });
        (w, a, b)
    }

    fn data(w: &mut World, i: u32) -> &mut ItemData {
        w.get_mut(i).unwrap().item.as_mut().unwrap()
    }

    fn set_props(w: &mut World, i: u32, properties: &[i32], powers: &[i32]) {
        let props = &mut data(w, i).props;
        props.properties = properties.to_vec();
        props.powers = powers.to_vec();
    }

    fn merges(w: &World, this: u32, other: u32) -> bool {
        ItemRecords { world: w, data: None }.can_merge_with(this, other)
    }

    /// Items alike in every compared field, with no properties, merge: the answer is 1 from 0x00755BA5 and the walk does
    /// not run (0x00755BE3).
    #[test]
    fn can_merge_with_0x00755a70_merges_alike_items_with_no_properties() {
        let (w, a, b) = pair();
        assert!(merges(&w, a, b));
        assert!(merges(&w, b, a));
    }

    /// The tags are compared exactly, case and all (the wstring `operator==` at 0x00755A89).
    #[test]
    fn can_merge_with_0x00755a70_needs_the_same_tag_case_and_all() {
        let (mut w, a, b) = pair();
        w.get_mut(b).unwrap().tag = "Gem".into();
        assert!(!merges(&w, a, b));
        w.get_mut(b).unwrap().tag = "ring".into();
        assert!(!merges(&w, a, b));
    }

    /// MaterialType (+0x4FC) must be the same (0x00755AAE).
    #[test]
    fn can_merge_with_0x00755a70_needs_the_same_material() {
        let (mut w, a, b) = pair();
        data(&mut w, b).material += 1;
        assert!(!merges(&w, a, b));
    }

    /// The ability (+0x660) must be the same (0x00755ACE).
    #[test]
    fn can_merge_with_0x00755a70_needs_the_same_ability() {
        let (mut w, a, b) = pair();
        data(&mut w, b).ability += 1;
        assert!(!merges(&w, a, b));
    }

    /// The trade state (+0x5C0) must be the same (0x00755AEA).
    #[test]
    fn can_merge_with_0x00755a70_needs_the_same_trade_state() {
        let (mut w, a, b) = pair();
        data(&mut w, b).trade += 1;
        assert!(!merges(&w, a, b));
    }

    /// The damaged state (+0x5E0) must be the same (0x00755B06).
    #[test]
    fn can_merge_with_0x00755a70_needs_the_same_damaged_state() {
        let (mut w, a, b) = pair();
        let d = data(&mut w, b);
        d.damaged = !d.damaged;
        assert!(!merges(&w, a, b));
    }

    /// The indestructible flag (+0x640) must be the same (0x00755B22).
    #[test]
    fn can_merge_with_0x00755a70_needs_the_same_indestructible_flag() {
        let (mut w, a, b) = pair();
        let d = data(&mut w, b);
        d.indestructible = !d.indestructible;
        assert!(!merges(&w, a, b));
    }

    /// The irremovable flag (+0x630) must be the same (0x00755B3E).
    #[test]
    fn can_merge_with_0x00755a70_needs_the_same_irremovable_flag() {
        let (mut w, a, b) = pair();
        let d = data(&mut w, b);
        d.irremovable = !d.irremovable;
        assert!(!merges(&w, a, b));
    }

    /// Property lists of different lengths do not merge (0x00755B99), even where every id of the shorter is in the longer.
    #[test]
    fn can_merge_with_0x00755a70_needs_property_lists_of_the_same_length() {
        let (mut w, a, b) = pair();
        set_props(&mut w, a, &[PROP_A], &[POWER]);
        set_props(&mut w, b, &[PROP_A, PROP_B], &[POWER, POWER]);
        assert!(!merges(&w, a, b));
        assert!(!merges(&w, b, a));
    }

    /// An id of `this`'s not in `other`'s list fails the merge (`IndexOf` -1, 0x00755C1F); the same ids in another order,
    /// each with its power, merge.
    #[test]
    fn can_merge_with_0x00755a70_finds_each_id_in_the_others_list_in_any_order() {
        let (mut w, a, b) = pair();
        set_props(&mut w, a, &[PROP_A, PROP_B], &[POWER, POWER + 1]);
        set_props(&mut w, b, &[PROP_B, PROP_A], &[POWER + 1, POWER]);
        assert!(merges(&w, a, b));
        set_props(&mut w, b, &[PROP_B, PROP_B], &[POWER + 1, POWER + 1]);
        assert!(!merges(&w, a, b));
    }

    /// An id found must have the same power: `this`'s at its own index, `other`'s at the index found (0x00755C66).
    #[test]
    fn can_merge_with_0x00755a70_needs_each_found_id_to_have_the_same_power() {
        let (mut w, a, b) = pair();
        set_props(&mut w, a, &[PROP_A, PROP_B], &[POWER, POWER]);
        set_props(&mut w, b, &[PROP_B, PROP_A], &[POWER, POWER + 1]);
        assert!(!merges(&w, a, b));
    }

    /// The walk is over `this`'s ids, each looked up at its first place in `other`'s (0x00755C15): with an id repeated on
    /// one side the answer depends on which item asks.
    #[test]
    fn can_merge_with_0x00755a70_walks_this_and_looks_up_the_first_match_in_other() {
        let (mut w, a, b) = pair();
        set_props(&mut w, a, &[PROP_A, PROP_A], &[POWER, POWER]);
        set_props(&mut w, b, &[PROP_A, PROP_B], &[POWER, POWER]);
        assert!(merges(&w, a, b));
        assert!(!merges(&w, b, a));
        // The first A in `other`'s list decides: a later A with `this`'s power does not help.
        set_props(&mut w, a, &[PROP_A, PROP_B], &[POWER, POWER]);
        set_props(&mut w, b, &[PROP_A, PROP_A], &[POWER + 1, POWER]);
        assert!(!merges(&w, a, b));
    }

    /// A power past the end of its list reads as the default element, 0 (`s_default` 0x00C1D204, read at 0x00755C3F and
    /// 0x00755C5F): it matches a stored 0 and nothing else.
    #[test]
    fn can_merge_with_0x00755a70_reads_a_missing_power_as_the_default() {
        let (mut w, a, b) = pair();
        set_props(&mut w, a, &[PROP_A], &[]);
        set_props(&mut w, b, &[PROP_A], &[DEFAULT_POWER]);
        assert!(merges(&w, a, b));
        assert!(merges(&w, b, a));
        set_props(&mut w, b, &[PROP_A], &[POWER]);
        assert!(!merges(&w, a, b));
        assert!(!merges(&w, b, a));
    }

    /// Items alike in all seven fields whose property lists match id for id and power for power merge (0x00755C89).
    #[test]
    fn can_merge_with_0x00755a70_merges_items_whose_properties_match() {
        let (mut w, a, b) = pair();
        for i in [a, b] {
            set_props(&mut w, i, &[PROP_A, PROP_B], &[POWER, POWER + 1]);
            let d = data(&mut w, i);
            d.material = 5;
            d.damaged = true;
        }
        assert!(merges(&w, a, b));
    }

    /// `CanStack` (0x00755CB0) asks `CanMergeWith` of `this` with `arg` pushed (`MOV ECX, EBX`, `PUSH ESI` at
    /// 0x00755CE8): where the merge is not symmetric, `this` decides.
    #[test]
    fn can_stack_0x00755cb0_asks_can_merge_with_of_this_with_arg() {
        let (mut w, a, b) = pair();
        for i in [a, b] {
            let d = data(&mut w, i);
            d.base_item = STACKING;
            d.stack = 1;
        }
        set_props(&mut w, a, &[PROP_A, PROP_A], &[POWER, POWER]);
        set_props(&mut w, b, &[PROP_A, PROP_B], &[POWER, POWER]);
        let r = ItemRecords {
            world: &w,
            data: Some(&Stacks),
        };
        assert!(r.can_stack(a, b));
        assert!(!r.can_stack(b, a));
    }
}

#[cfg(test)]
mod removal_tests {
    use super::*;
    use crate::game::items::ItemTemplate;
    use crate::scripting::commands::names::{
        COUNT_ITEMS_BY_TAG, GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_TYPE, INT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use std::sync::Arc;

    /// A chest in its own area, holding one item tagged "gem" in its backpack.
    fn chest_with_gem() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let gem = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.owner = chest;
        w.get_mut(gem).unwrap().item = Some(data);
        w.get_mut(chest).unwrap().inventory.push(gem);
        (w, chest, gem)
    }

    /// "rec": prints the event's type, then how many items tagged "gem" its owner holds.
    struct Recorder(Arc<Script>);

    impl Scripts for Recorder {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "rec").then(|| self.0.clone())
        }
    }

    fn recorder() -> Recorder {
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Const(Value::Int(0)),
            Op::Const(Value::String(Arc::from("gem"))),
            Op::SelfObject,
            Op::Action {
                command: COUNT_ITEMS_BY_TAG,
                args: 2,
            },
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Retn,
        ];
        Recorder(Arc::new(Script::assemble("rec", ops)))
    }

    /// `ItemPossessor::OnItemRemoved` (0x007633C0) sets the item's possessor (+0x440) to -1 (0x007633C8-0x007633D0): the
    /// item taken off its holder is held by no one.
    #[test]
    fn on_item_removed_0x007633c0_leaves_the_item_held_by_no_one() {
        let (mut w, chest, gem) = chest_with_gem();
        let from = Functions::new(&mut w).take_item(gem);
        assert_eq!(from, chest);
        let item = w.get(gem).unwrap().item.as_ref().unwrap();
        assert_eq!(item.owner, OBJECT_INVALID);
        assert!(!w.get(chest).unwrap().inventory.contains(&gem));
    }

    /// `ItemPossessor::OnItemRemoved` (0x007633C0) raises INVENTORY_REMOVED on the holder with the item as object 0 (the
    /// CALL 0x00763240 at 0x007633D8, ECX the holder, the item pushed); queued where the flags have no 0x400.
    #[test]
    fn on_item_removed_0x007633c0_tells_the_holder_inventory_removed_with_the_item() {
        let (mut w, chest, gem) = chest_with_gem();
        Functions::new(&mut w).take_item(gem);
        let told: Vec<(u32, Vec<u32>, Vec<i32>)> = w
            .pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == EVENT_INVENTORY_REMOVED)
            .map(|(to, q)| (to, q.event.objects.clone(), q.event.ints.clone()))
            .collect();
        assert_eq!(told, [(chest, vec![gem], vec![0])]);
    }

    /// `ItemPossessor::OnItemRemoved` (0x007633C0) clears the possessor (0x007633D0) before it raises the event (0x007633D8):
    /// a handler run at once (the flag 0x400) finds the item no longer its holder's.
    #[test]
    fn on_item_removed_0x007633c0_runs_a_handler_at_once_after_the_item_has_left() {
        let (mut w, chest, gem) = chest_with_gem();
        w.get_mut(chest).unwrap().script = "rec".into();
        let mut scripts = recorder();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        f.with_flags(DELIVER_NOW, |f| f.take_item(gem));
        let digits: Vec<String> = f
            .log
            .iter()
            .map(|l| l.chars().filter(char::is_ascii_digit).collect())
            .collect();
        assert_eq!(
            digits,
            [EVENT_INVENTORY_REMOVED.to_string(), "0".to_owned()],
            "{:?}",
            f.log
        );
        drop(f);
        assert_eq!(w.get(gem).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
    }

    /// The INVENTORY_REMOVED events queued: (to whom, its objects, its ints).
    fn removed(w: &World) -> Vec<(u32, Vec<u32>, Vec<i32>)> {
        w.pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == EVENT_INVENTORY_REMOVED)
            .map(|(to, q)| (to, q.event.objects.clone(), q.event.ints.clone()))
            .collect()
    }

    /// `ItemPossessor::RaiseInventoryRemovedEvent` (0x00763240): the global flag 0x2 ([`NO_EVENTS`], TEST at 0x00763263)
    /// raises nothing; the item still leaves.
    #[test]
    fn raise_inventory_removed_event_0x00763240_raises_nothing_under_the_flag_0x2() {
        let (mut w, chest, gem) = chest_with_gem();
        Functions::new(&mut w).with_flags(NO_EVENTS, |f| f.take_item(gem));
        assert_eq!(removed(&w), []);
        assert!(!w.get(chest).unwrap().inventory.contains(&gem));
    }

    /// Made ammunition (item +0x5D0, the JNZ at 0x007632B0) raises no INVENTORY_REMOVED.
    #[test]
    fn raise_inventory_removed_event_0x00763240_raises_nothing_for_made_ammunition() {
        let (mut w, _, gem) = chest_with_gem();
        w.get_mut(gem).unwrap().item.as_mut().unwrap().made = true;
        Functions::new(&mut w).take_item(gem);
        assert_eq!(removed(&w), []);
    }

    /// A holder that has switched event 7 off (`CCObject::IsEventEnabled(7)` not 1, the JNZ at 0x00763299) is told nothing.
    #[test]
    fn raise_inventory_removed_event_0x00763240_skips_a_holder_with_the_event_off() {
        let (mut w, chest, gem) = chest_with_gem();
        w.set_event_enabled(chest, EVENT_INVENTORY_REMOVED, false);
        Functions::new(&mut w).take_item(gem);
        assert_eq!(removed(&w), []);
    }

    /// "int0": prints the current event's int 0 (`GetEventInteger(ev, 0)`).
    fn int_0_printer() -> Recorder {
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Retn,
        ];
        Recorder(Arc::new(Script::assemble("rec", ops)))
    }

    /// With the flag 0x400 the event is delivered at once (`DeliverNow` 0x0064AD80, CALL at 0x00763376) with int 0 set to 1
    /// (`SetInteger(0, 1)` at 0x00763360), and nothing is queued.
    #[test]
    fn raise_inventory_removed_event_0x00763240_delivers_at_once_with_int_0_one() {
        let (mut w, chest, gem) = chest_with_gem();
        w.get_mut(chest).unwrap().script = "rec".into();
        let mut scripts = int_0_printer();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        f.with_flags(DELIVER_NOW, |f| f.take_item(gem));
        let digits: Vec<String> = f
            .log
            .iter()
            .map(|l| l.chars().filter(char::is_ascii_digit).collect())
            .collect();
        assert_eq!(digits, ["1"], "{:?}", f.log);
        drop(f);
        assert_eq!(removed(&w), [], "delivered, not queued");
    }

    /// `CCParty::OnItemRemoved` (0x00631470) raises the event on the party (its base call, 0x00631479) and then again on the
    /// controlled creature's possessor (0x006314A2): both told, each with the item, queued with int 0 = 0.
    #[test]
    fn raise_inventory_removed_event_0x00763240_tells_the_party_then_the_controlled_creature() {
        let (mut w, _) = crate::test_support::world();
        let (party, controlled) = (w.party(), crate::game::party::selection::controlled(&w));
        assert_ne!(controlled, OBJECT_INVALID);
        let gem = w.add(ObjectType::Item, "gem", "gem", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.owner = party;
        w.get_mut(gem).unwrap().item = Some(data);
        w.get_mut(party).unwrap().inventory.push(gem);
        Functions::new(&mut w).take_item(gem);
        assert_eq!(
            removed(&w),
            [(party, vec![gem], vec![0]), (controlled, vec![gem], vec![0])]
        );
    }

    /// [`chest_with_gem`] with two more "gem" items after the first: the world, the chest, the three items in order.
    fn chest_of_three_gems() -> (World, u32, [u32; 3]) {
        let (mut w, chest, first) = chest_with_gem();
        let area = w.get(chest).unwrap().area;
        let mut more = || {
            let gem = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
            let mut data = ItemData::of(&ItemTemplate::default());
            data.owner = chest;
            w.get_mut(gem).unwrap().item = Some(data);
            w.get_mut(chest).unwrap().inventory.push(gem);
            gem
        };
        let (second, third) = (more(), more());
        (w, chest, [first, second, third])
    }

    /// A stored-items entry noting `item` as `owner`'s, slot 0 of set 0.
    fn note_stored(w: &mut World, item: u32, owner: u32) {
        let stored = crate::game::party::stored_items::StoredItem {
            owner,
            slot: 0,
            weapon_set: 0,
        };
        w.party_state.stored_items.insert(item, stored);
    }

    /// `CCPlaceable::OnItemRemoved` (0x0074FC60) has the party forget the item taken out of the chest (`ForgetStoredItem`
    /// 0x00636250, CALL at 0x0074FC9C, the item's id at 0x0074FC94): its entry is erased, another item's stays.
    #[test]
    fn on_item_removed_0x0074fc60_has_the_party_forget_the_item_alone() {
        let (mut w, chest, [a, b, _]) = chest_of_three_gems();
        let party = w.party();
        note_stored(&mut w, a, party);
        note_stored(&mut w, b, party);
        Functions::new(&mut w).take_item(a);
        assert!(
            !w.party_state.stored_items.contains_key(&a),
            "the item taken is forgotten"
        );
        assert!(
            w.party_state.stored_items.contains_key(&b),
            "another item's entry stays"
        );
        assert!(!w.get(chest).unwrap().inventory.contains(&a));
    }

    /// `ForgetStoredItem` is given the item's id alone (PUSH EAX at 0x0074FC99): an entry noting a follower as the owner is
    /// erased as the party's is.
    #[test]
    fn on_item_removed_0x0074fc60_forgets_the_item_whoever_stored_it() {
        let (mut w, chest, gem) = chest_with_gem();
        let area = w.get(chest).unwrap().area;
        let follower = w.add(ObjectType::Creature, "f", "f", area, Vec3::ZERO);
        note_stored(&mut w, gem, follower);
        Functions::new(&mut w).take_item(gem);
        assert!(!w.party_state.stored_items.contains_key(&gem));
    }

    /// `HandleEmptiedContainer` (0x0074E710, CALL at 0x0074FCA7) runs after the removal: a chest left empty, with no
    /// +0x618 flag, has its innate type-2 effects removed (0x0074E81E); while it still holds an item it is left as it was.
    #[test]
    fn on_item_removed_0x0074fc60_handles_the_chest_once_it_is_emptied() {
        let (mut w, chest, [a, b, c]) = chest_of_three_gems();
        let innate = |id: i32, kind: i32| crate::game::effects::EffectData {
            id,
            kind,
            duration_type: crate::game::effects::DURATION_INNATE,
            ..Default::default()
        };
        w.get_mut(chest).unwrap().effects = vec![
            innate(1, crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER),
            innate(2, crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER + 1),
        ]
        .into();
        let ids = |w: &World| {
            let listed = &w.get(chest).unwrap().effects;
            listed.iter().filter(|e| !e.invalid).map(|e| e.id).collect::<Vec<i32>>()
        };
        Functions::new(&mut w).take_item(a);
        Functions::new(&mut w).take_item(b);
        assert_eq!(ids(&w), [1, 2], "still holding an item: nothing done");
        Functions::new(&mut w).take_item(c);
        assert_eq!(ids(&w), [2], "emptied: the innate type-2 effect removed");
    }
}

#[cfg(test)]
// `ListItemLocation::ReAddItem` (0x007CA770): an item of a list location taken out whole and added again under the flags 0x46.
mod re_add_item_tests {
    use super::*;
    use crate::game::items::ItemTemplate;

    /// Fixture: a material type.
    const MATERIAL: i32 = 1;
    /// Fixture: another material type.
    const OTHER_MATERIAL: i32 = 2;
    /// Fixture: a material type no other item has.
    const LONE_MATERIAL: i32 = 3;

    /// An item held by `holder`, last in its list, of the material given.
    fn held_item(w: &mut World, holder: u32, material: i32) -> u32 {
        let item = w.add(ObjectType::Item, "sword", "sword", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.material = material;
        data.owner = holder;
        w.get_mut(item).unwrap().item = Some(data);
        w.get_mut(holder).unwrap().inventory.push(item);
        item
    }

    /// A chest in its own area holding three items, the middle one of another material: (world, chest, [a, b, c]).
    fn chest_of_three() -> (World, u32, [u32; 3]) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let items = [MATERIAL, OTHER_MATERIAL, MATERIAL].map(|m| held_item(&mut w, chest, m));
        (w, chest, items)
    }

    fn set_material(w: &mut World, item: u32, material: i32) {
        w.get_mut(item).unwrap().item.as_mut().unwrap().material = material;
    }

    /// The INVENTORY_ADDED and INVENTORY_REMOVED events queued.
    fn inventory_events(w: &World) -> Vec<i32> {
        w.pending_events()
            .into_iter()
            .map(|(_, q)| q.event.kind)
            .filter(|&k| k == EVENT_INVENTORY_ADDED || k == EVENT_INVENTORY_REMOVED)
            .collect()
    }

    /// Taken out (0x007CA7CC) and added again (`Backpack::AddItem` 0x00761940 at 0x007CA7DF), the item is placed where
    /// `FindLocationFor` (0x007CA5E0) says: just before the first entry it `CanMergeWith` (0x00755A70), at the end where none.
    #[test]
    fn re_add_item_0x007ca770_places_the_item_beside_the_first_it_merges_with_or_at_the_end() {
        let (mut w, chest, [a, b, c]) = chest_of_three();
        set_material(&mut w, b, MATERIAL);
        re_add_item(&mut Functions::new(&mut w), b, chest);
        assert_eq!(w.get(chest).unwrap().inventory, [b, a, c]);
        set_material(&mut w, b, LONE_MATERIAL);
        re_add_item(&mut Functions::new(&mut w), b, chest);
        assert_eq!(w.get(chest).unwrap().inventory, [a, c, b]);
    }

    /// The remove's count is -1 (`PUSH -0x1` at 0x007CA7B7): the whole item goes out and comes back, never a split-off part of
    /// it; it is the same object, held by the same holder, its stack whole.
    #[test]
    fn re_add_item_0x007ca770_moves_the_item_whole_and_keeps_it_in_its_holder() {
        let (mut w, chest, [_, b, _]) = chest_of_three();
        w.get_mut(b).unwrap().item.as_mut().unwrap().stack = 5;
        let before = w.ids();
        re_add_item(&mut Functions::new(&mut w), b, chest);
        assert_eq!(w.ids(), before, "no copy made");
        assert_eq!(w.get(chest).unwrap().inventory.len(), 3);
        let data = w.get(b).unwrap().item.as_ref().unwrap();
        assert_eq!((data.owner, data.stack), (chest, 5));
    }

    /// The flags or'd with 0x46 (0x007CA79F): no INVENTORY_REMOVED nor INVENTORY_ADDED (0x2), which the same take and add
    /// raise without them.
    #[test]
    fn re_add_item_0x007ca770_raises_no_inventory_event() {
        let (mut w, chest, [_, b, _]) = chest_of_three();
        re_add_item(&mut Functions::new(&mut w), b, chest);
        assert!(inventory_events(&w).is_empty());
        // The same take and add without the flags raise both.
        let mut f = Functions::new(&mut w);
        f.take_item(b);
        f.add_item(b, chest);
        let mut raised = inventory_events(&w);
        raised.sort_unstable();
        let mut both = [EVENT_INVENTORY_REMOVED, EVENT_INVENTORY_ADDED];
        both.sort_unstable();
        assert_eq!(raised, both);
    }

    /// Into the party's inventory, the flags 0x46 hold 0x4 and 0x40: no "Items received" alert and no newly-acquired mark,
    /// both of which the party's `OnItemAdded` (0x006313A0) gives a plain add.
    #[test]
    fn re_add_item_0x007ca770_gives_the_party_no_alert_and_no_new_mark() {
        let mut w = World::default();
        w.create_party();
        let party = w.party();
        let [_, b, _] = [MATERIAL, OTHER_MATERIAL, MATERIAL].map(|m| held_item(&mut w, party, m));
        re_add_item(&mut Functions::new(&mut w), b, party);
        assert!(!w.interface.items_alert);
        assert!(!w.get(b).unwrap().item.as_ref().unwrap().newly_acquired);
        assert!(w.get(party).unwrap().inventory.contains(&b));
        // A plain take and add gives both.
        let mut f = Functions::new(&mut w);
        f.take_item(b);
        f.add_item(b, party);
        assert!(w.interface.items_alert);
        assert!(w.get(b).unwrap().item.as_ref().unwrap().newly_acquired);
    }

    /// The flags are put back as they were (0x007CA7ED writes the value saved at 0x007CA79D), bits 0x46 included where they
    /// were clear.
    #[test]
    fn re_add_item_0x007ca770_puts_the_flags_back() {
        let (mut w, chest, [_, b, _]) = chest_of_three();
        w.inventory_flags = DELIVER_NOW;
        re_add_item(&mut Functions::new(&mut w), b, chest);
        assert_eq!(w.inventory_flags, DELIVER_NOW);
    }

    /// The remove runs the holder's OnItemRemoved whatever the flags: a placeable's (`CCPlaceable::OnItemRemoved` 0x0074FC60)
    /// has the party forget the item as stored (`ForgetStoredItem` 0x00636250, CALL at 0x0074FC9C), and the add notes nothing.
    #[test]
    fn re_add_item_0x007ca770_has_the_party_forget_a_chests_item_as_stored() {
        let (mut w, chest, [a, b, _]) = chest_of_three();
        let stored = crate::game::party::stored_items::StoredItem {
            owner: chest,
            slot: 0,
            weapon_set: 0,
        };
        w.party_state.stored_items.insert(a, stored);
        w.party_state.stored_items.insert(b, stored);
        re_add_item(&mut Functions::new(&mut w), b, chest);
        assert!(!w.party_state.stored_items.contains_key(&b));
        assert!(
            w.party_state.stored_items.contains_key(&a),
            "only the item re-added is forgotten"
        );
    }

    /// Fixture: a base item that stacks.
    const STACKING: i32 = 27;
    /// Fixture: its bitm_base StackSize.
    const STACK_SIZE: i32 = 10;

    /// bitm_base with the one stacking base item.
    struct StackSizes;

    impl Data for StackSizes {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == BITM_BASE && column.eq_ignore_ascii_case("StackSize") && row == STACKING).then_some(STACK_SIZE)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The add is the location's `Add` (0x00762240) and 0x46 has no bit 0, so its merges run: an item that stacks and that an
    /// entry now takes (`CanStack` 0x00755CB0, `MergeStack` 0x00755D10) goes onto that entry's stack and is itself destroyed
    /// (its slot 0x198, 0x007624A9), still with no event.
    #[test]
    fn re_add_item_0x007ca770_merges_a_stacking_item_onto_the_entry_that_now_takes_it() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let [a, b] = [(MATERIAL, 3), (OTHER_MATERIAL, 4)].map(|(material, stack)| {
            let item = held_item(&mut w, chest, material);
            let data = w.get_mut(item).unwrap().item.as_mut().unwrap();
            data.base_item = STACKING;
            data.stack = stack;
            item
        });
        let stack_sizes = StackSizes;
        // Unlike in material, the two stay apart.
        {
            let mut f = Functions::new(&mut w);
            f.data = Some(&stack_sizes);
            re_add_item(&mut f, b, chest);
        }
        assert_eq!(w.get(chest).unwrap().inventory, [a, b]);
        // Alike, B goes onto A.
        set_material(&mut w, b, MATERIAL);
        {
            let mut f = Functions::new(&mut w);
            f.data = Some(&stack_sizes);
            re_add_item(&mut f, b, chest);
        }
        assert_eq!(w.get(chest).unwrap().inventory, [a]);
        assert_eq!(w.get(a).unwrap().item.as_ref().unwrap().stack, 7);
        assert!(w.get(b).is_none(), "the merged item is destroyed");
        assert!(inventory_events(&w).is_empty());
    }
}

#[cfg(test)]
// `ItemPossessor::RaiseInventoryAddedEvent` (0x00763100): the INVENTORY_ADDED an owner is told of an item added.
mod added_event_tests {
    use super::*;
    use crate::game::items::ItemTemplate;
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_TYPE, INT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use std::sync::Arc;

    /// A chest in its own area, its script "rec", and an item held by no one.
    fn chest_and_gem() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        w.get_mut(chest).unwrap().script = "rec".into();
        let gem = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
        w.get_mut(gem).unwrap().item = Some(ItemData::of(&ItemTemplate::default()));
        (w, chest, gem)
    }

    /// "rec": prints its event's type, then the event's int 0.
    struct Recorder(Arc<Script>);

    impl Scripts for Recorder {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "rec").then(|| self.0.clone())
        }
    }

    fn recorder() -> Recorder {
        let print = |ops: &mut Vec<Op>| {
            ops.extend([
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
            ]);
        };
        let mut ops = vec![
            Op::Const(Value::Int(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
        ];
        print(&mut ops);
        ops.extend([
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
        ]);
        print(&mut ops);
        ops.push(Op::Retn);
        Recorder(Arc::new(Script::assemble("rec", ops)))
    }

    /// The digits of each line a run printed.
    fn digits(log: &[String]) -> Vec<String> {
        log.iter()
            .map(|l| l.chars().filter(char::is_ascii_digit).collect())
            .collect()
    }

    /// The INVENTORY_ADDED events queued: to whom, creator, target, objects, ints.
    fn added(w: &World) -> Vec<(u32, u32, u32, Vec<u32>, Vec<i32>)> {
        w.pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == EVENT_INVENTORY_ADDED)
            .map(|(to, q)| {
                (
                    to,
                    q.event.creator,
                    q.event.target,
                    q.event.objects.clone(),
                    q.event.ints.clone(),
                )
            })
            .collect()
    }

    /// The global flag 0x2 (`TEST byte ptr [0x00c371b4], 0x2` / JNZ at 0x00763123) raises nothing.
    #[test]
    fn raise_inventory_added_event_0x00763100_raises_nothing_under_the_flag_2() {
        let (mut w, chest, gem) = chest_and_gem();
        Functions::new(&mut w).with_flags(NO_EVENTS, |f| f.inventory_event(EVENT_INVENTORY_ADDED, chest, gem));
        assert!(added(&w).is_empty());
    }

    /// An owner that is not there (`GetObjectById` null, the JZ at 0x00763147) is told nothing, and nothing is queued.
    #[test]
    fn raise_inventory_added_event_0x00763100_raises_nothing_for_an_owner_not_there() {
        let (mut w, chest, gem) = chest_and_gem();
        let gone = chest + 1000;
        assert!(w.get(gone).is_none());
        Functions::new(&mut w).inventory_event(EVENT_INVENTORY_ADDED, gone, gem);
        assert!(added(&w).is_empty());
    }

    /// An owner that has switched INVENTORY_ADDED off (`IsEventEnabled(6)` not 1, 0x00763159) is told nothing; switched
    /// back on, it is.
    #[test]
    fn raise_inventory_added_event_0x00763100_raises_nothing_to_an_owner_that_switched_it_off() {
        let (mut w, chest, gem) = chest_and_gem();
        w.set_event_enabled(chest, EVENT_INVENTORY_ADDED, false);
        Functions::new(&mut w).inventory_event(EVENT_INVENTORY_ADDED, chest, gem);
        assert!(added(&w).is_empty());
        w.set_event_enabled(chest, EVENT_INVENTORY_ADDED, true);
        Functions::new(&mut w).inventory_event(EVENT_INVENTORY_ADDED, chest, gem);
        assert_eq!(added(&w).len(), 1);
    }

    /// Made ammunition (the item's +0x5D0, the JNZ at 0x00763170) raises nothing.
    #[test]
    fn raise_inventory_added_event_0x00763100_raises_nothing_for_made_ammunition() {
        let (mut w, chest, gem) = chest_and_gem();
        w.get_mut(gem).unwrap().item.as_mut().unwrap().made = true;
        Functions::new(&mut w).inventory_event(EVENT_INVENTORY_ADDED, chest, gem);
        assert!(added(&w).is_empty());
    }

    /// The event is INVENTORY_ADDED (6, 0x007631A8), to the owner from the owner (+0x24 at 0x007631AF; the owner pushed
    /// twice, 0x007631E6/0x007631E7), the item its object 0 (`SetObject(0, item)` 0x007631BC) and, queued, its int 0 0
    /// (0x007631D3).
    #[test]
    fn raise_inventory_added_event_0x00763100_tells_the_owner_with_the_item() {
        let (mut w, chest, gem) = chest_and_gem();
        Functions::new(&mut w).inventory_event(EVENT_INVENTORY_ADDED, chest, gem);
        assert_eq!(EVENT_INVENTORY_ADDED, 6);
        assert_eq!(added(&w), [(chest, chest, chest, vec![gem], vec![0])]);
    }

    /// Without the flag 0x400 the event is queued (`AddEventDeltaTime(0, 0, ..)` 0x007631EC): no script runs in the call, and
    /// only `AIMaster::Update`'s drain delivers it, so it waits while the world is held and runs once the hold ends.
    #[test]
    fn raise_inventory_added_event_0x00763100_queued_waits_while_the_world_is_held() {
        let (mut w, chest, gem) = chest_and_gem();
        let mut scripts = recorder();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        f.inventory_event(EVENT_INVENTORY_ADDED, chest, gem);
        assert!(f.log.is_empty(), "{:?}", f.log);
        drop(f);
        w.set_held(true);
        let held = crate::scripting::events::dispatch(&mut w, &mut scripts, None);
        assert!(held.log.is_empty(), "{:?}", held.log);
        assert_eq!(added(&w).len(), 1);
        w.set_held(false);
        let done = crate::scripting::events::dispatch(&mut w, &mut scripts, None);
        assert_eq!(digits(&done.log), [EVENT_INVENTORY_ADDED.to_string(), "0".to_owned()]);
        assert!(added(&w).is_empty());
    }

    /// Under the flag 0x400 (0x007631C1) the event's int 0 is 1 (`SetInteger(0, 1)` 0x0076320A) and it is delivered at once
    /// (`DeliverNow` 0x00763220): the owner's script has run when the call returns, nothing queued.
    #[test]
    fn raise_inventory_added_event_0x00763100_delivers_at_once_under_the_flag_0x400() {
        let (mut w, chest, gem) = chest_and_gem();
        let mut scripts = recorder();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        f.with_flags(DELIVER_NOW, |f| f.inventory_event(EVENT_INVENTORY_ADDED, chest, gem));
        assert_eq!(
            digits(&f.log),
            [EVENT_INVENTORY_ADDED.to_string(), "1".to_owned()],
            "{:?}",
            f.log
        );
        drop(f);
        assert!(added(&w).is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::items::ItemTemplate;
    use crate::game::items::can_use::NO_ITEM_ABILITY;
    use crate::scripting::commands::names::{HAS_ABILITY, INT_TO_STRING, PRINT_STRING};
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use std::sync::Arc;

    /// Fixture: an item ability, a row of abi_base.
    const ABILITY: i32 = 20;
    /// `EVENT_TYPE_ABILITY_ACQUIRED` (script.ldf).
    const ABILITY_ACQUIRED: i32 = 73;

    /// An item no one holds, of `ability`, tagged `tag`.
    fn item(w: &mut World, ability: i32, tag: &str) -> u32 {
        let i = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: 1,
            stack: 1,
            ..ItemTemplate::default()
        });
        data.ability = ability;
        w.get_mut(i).unwrap().item = Some(data);
        i
    }

    /// The item moved into the party's pack with the global flags `bits` held.
    fn add(w: &mut World, item: u32, bits: u32) {
        let party = w.party();
        assert!(Functions::new(w).with_flags(bits, |f| f.move_into(item, party)));
    }

    /// The INVENTORY_ADDED events queued: (to whom, object 0).
    fn added(w: &mut World) -> Vec<(u32, u32)> {
        crate::test_support::events(w)
            .into_iter()
            .filter(|e| e.1 == EVENT_INVENTORY_ADDED)
            .map(|(to, _, o, _)| (to, o))
            .collect()
    }

    fn has(w: &World, c: u32, ability: i32) -> bool {
        w.get(c).unwrap().abilities.contains(&ability)
    }

    fn newly_acquired(w: &World, i: u32) -> bool {
        w.get(i).unwrap().item.as_ref().unwrap().newly_acquired
    }

    /// `CCParty::OnItemAdded` (0x006313A0) raises INVENTORY_ADDED with the item on the party (`ItemPossessor::OnItemAdded`,
    /// CALL 0x006313AA), then on the controlled creature (`RaiseInventoryAddedEvent`, CALL 0x00631415).
    #[test]
    fn on_item_added_0x006313a0_tells_the_party_then_the_controlled_creature() {
        let (mut w, _) = crate::test_support::world();
        let (party, controlled) = (w.party(), crate::game::party::selection::controlled(&w));
        assert_ne!(controlled, OBJECT_INVALID);
        let i = item(&mut w, NO_ITEM_ABILITY, "a");
        add(&mut w, i, 0);
        assert_eq!(added(&mut w), [(party, i), (controlled, i)]);
    }

    /// With the flag 0x2 (`JNZ` at 0x006313E8) the controlled creature is told nothing and no "Items received" alert is
    /// raised.
    #[test]
    fn on_item_added_0x006313a0_raises_no_event_and_no_alert_under_flag_2() {
        let (mut w, _) = crate::test_support::world();
        let i = item(&mut w, NO_ITEM_ABILITY, "a");
        add(&mut w, i, NO_EVENTS);
        assert!(added(&mut w).is_empty());
        assert!(!crate::gui::interface_queues::take_items_alert(&mut w));
    }

    /// An add that leaves the backpack's entries at or above its limit marks the pack full (`JL` at 0x006313D8, 0x006313DA),
    /// whatever the flags; one that leaves them below does not.
    #[test]
    fn on_item_added_0x006313a0_marks_the_pack_full_at_its_limit() {
        let (mut w, _) = crate::test_support::world();
        let party = w.party();
        w.get_mut(party)
            .unwrap()
            .state
            .insert(crate::game::items::list_item_location::MAX_SLOTS, 2);
        let (a, b) = (item(&mut w, NO_ITEM_ABILITY, "a"), item(&mut w, NO_ITEM_ABILITY, "b"));
        add(&mut w, a, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        assert!(!w.party_state.inventory_full);
        add(&mut w, b, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        assert!(w.party_state.inventory_full);
    }

    /// The "Items received" alert (CALL 0x00631429) is raised without the flags 0x2 and 0x4; with 0x4 alone it is not, and
    /// INVENTORY_ADDED still is (`JNZ` at 0x00631421).
    #[test]
    fn on_item_added_0x006313a0_alerts_unless_flag_4_which_keeps_the_event() {
        let (mut w, _) = crate::test_support::world();
        let party = w.party();
        let (a, b) = (item(&mut w, NO_ITEM_ABILITY, "a"), item(&mut w, NO_ITEM_ABILITY, "b"));
        add(&mut w, a, 0);
        assert!(crate::gui::interface_queues::take_items_alert(&mut w));
        let _ = added(&mut w);
        add(&mut w, b, NO_ALERT);
        assert!(!crate::gui::interface_queues::take_items_alert(&mut w));
        assert!(added(&mut w).contains(&(party, b)));
    }

    /// The item is marked newly acquired (slot 0x54 of +0x620 with 1, 0x00631448) unless the flags hold 0x40 (`JNZ` at
    /// 0x00631435); the flag 0x2 does not stop the mark.
    #[test]
    fn on_item_added_0x006313a0_marks_the_item_newly_acquired_unless_flag_40() {
        let (mut w, _) = crate::test_support::world();
        let (a, b, c) = (
            item(&mut w, NO_ITEM_ABILITY, "a"),
            item(&mut w, NO_ITEM_ABILITY, "b"),
            item(&mut w, NO_ITEM_ABILITY, "c"),
        );
        add(&mut w, a, 0);
        add(&mut w, b, NO_NEW_MARK);
        add(&mut w, c, NO_EVENTS);
        assert!(newly_acquired(&w, a));
        assert!(!newly_acquired(&w, b));
        assert!(newly_acquired(&w, c));
    }

    /// An item whose ability is not 200000 gives the pool its ability (`AddItemAbilityToMembers`, CALL 0x00631460) whatever
    /// the flags; one of 200000 gives none (`CMP EAX,0x30D40 / JZ` at 0x0063145A).
    #[test]
    fn on_item_added_0x006313a0_gives_the_pool_the_items_ability_unless_none() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let none = item(&mut w, NO_ITEM_ABILITY, "a");
        add(&mut w, none, 0);
        assert!(!has(&w, hero, NO_ITEM_ABILITY));
        assert!(
            !crate::test_support::events(&mut w)
                .iter()
                .any(|e| e.1 == ABILITY_ACQUIRED)
        );
        let potion = item(&mut w, ABILITY, "b");
        add(&mut w, potion, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        assert!(has(&w, hero, ABILITY));
    }

    /// The ability is given last (CALL 0x00631460 after the raises): the controlled creature's INVENTORY_ADDED is queued
    /// ahead of its ABILITY_ACQUIRED.
    #[test]
    fn on_item_added_0x006313a0_queues_inventory_added_before_ability_acquired() {
        let (mut w, _) = crate::test_support::world();
        let controlled = crate::game::party::selection::controlled(&w);
        let potion = item(&mut w, ABILITY, "a");
        add(&mut w, potion, 0);
        assert!(has(&w, controlled, ABILITY));
        let kinds: Vec<i32> = crate::test_support::events(&mut w)
            .into_iter()
            .filter(|e| e.0 == controlled && [EVENT_INVENTORY_ADDED, ABILITY_ACQUIRED].contains(&e.1))
            .map(|e| e.1)
            .collect();
        assert_eq!(kinds, [EVENT_INVENTORY_ADDED, ABILITY_ACQUIRED]);
    }

    /// "rec": prints whether its owner has `ABILITY`.
    struct Recorder(Arc<Script>);

    impl Scripts for Recorder {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "rec").then(|| self.0.clone())
        }
    }

    fn recorder() -> Recorder {
        Recorder(Arc::new(Script::assemble(
            "rec",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(ABILITY)),
                Op::SelfObject,
                Op::Action {
                    command: HAS_ABILITY,
                    args: 2,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        )))
    }

    /// The digits of each line logged.
    fn digits(log: &[String]) -> Vec<String> {
        log.iter()
            .map(|l| l.chars().filter(char::is_ascii_digit).collect())
            .collect()
    }

    /// An item of `ability` in the party's pack, its events, alert and mark spent.
    fn packed(w: &mut World, ability: i32, tag: &str) -> u32 {
        let i = item(w, ability, tag);
        add(w, i, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        let _ = crate::test_support::events(w);
        i
    }

    /// The INVENTORY_REMOVED events queued: (to whom, object 0).
    fn removed(w: &mut World) -> Vec<(u32, u32)> {
        crate::test_support::events(w)
            .into_iter()
            .filter(|e| e.1 == EVENT_INVENTORY_REMOVED)
            .map(|(to, _, o, _)| (to, o))
            .collect()
    }

    /// `CCParty::OnItemRemoved` (0x00631470) leaves the item taken from the party's pack held by no one
    /// (`ItemPossessor::OnItemRemoved`, CALL 0x00631479).
    #[test]
    fn on_item_removed_0x00631470_leaves_the_party_item_held_by_no_one() {
        let (mut w, _) = crate::test_support::world();
        let party = w.party();
        let i = packed(&mut w, NO_ITEM_ABILITY, "a");
        assert_eq!(Functions::new(&mut w).take_item(i), party);
        assert_eq!(w.get(i).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(!w.backpack(party).contains(&i));
    }

    /// INVENTORY_REMOVED with the item goes to the party (CALL 0x00631479), then to the controlled creature
    /// (`RaiseInventoryRemovedEvent`, CALL 0x006314A9).
    #[test]
    fn on_item_removed_0x00631470_tells_the_party_then_the_controlled_creature() {
        let (mut w, _) = crate::test_support::world();
        let (party, controlled) = (w.party(), crate::game::party::selection::controlled(&w));
        assert_ne!(controlled, OBJECT_INVALID);
        let i = packed(&mut w, NO_ITEM_ABILITY, "a");
        Functions::new(&mut w).take_item(i);
        assert_eq!(removed(&mut w), [(party, i), (controlled, i)]);
    }

    /// An item of an ability that was its source takes the ability from the pool (`RemoveItemAbilityFromMembers`, CALL
    /// 0x006314C4); one of 200000 takes nothing and tells no one of a loss (`JZ` at 0x006314BE).
    #[test]
    fn on_item_removed_0x00631470_takes_the_items_ability_unless_none() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let none = packed(&mut w, NO_ITEM_ABILITY, "a");
        Functions::new(&mut w).take_item(none);
        assert!(
            !crate::test_support::events(&mut w)
                .iter()
                .any(|e| e.1 == ABILITY_ACQUIRED)
        );
        let potion = packed(&mut w, ABILITY, "b");
        assert!(has(&w, hero, ABILITY));
        Functions::new(&mut w).take_item(potion);
        assert!(!has(&w, hero, ABILITY));
    }

    /// The ability is taken after the raises (CALL 0x006314C4 after CALL 0x006314A9): an INVENTORY_REMOVED delivered at
    /// once (the flag 0x400) runs while the controlled creature still has it.
    #[test]
    fn on_item_removed_0x00631470_an_event_delivered_at_once_runs_before_the_ability_is_taken() {
        let (mut w, _) = crate::test_support::world();
        let controlled = crate::game::party::selection::controlled(&w);
        let potion = packed(&mut w, ABILITY, "a");
        assert!(has(&w, controlled, ABILITY));
        w.get_mut(controlled).unwrap().script = "rec".into();
        let mut scripts = recorder();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        f.with_flags(DELIVER_NOW, |f| f.take_item(potion));
        let seen = digits(&f.log);
        assert!(seen.iter().any(|d| d == "1"), "{:?}", f.log);
        assert!(!seen.iter().any(|d| d == "0"), "{:?}", f.log);
        drop(f);
        assert!(!has(&w, controlled, ABILITY));
    }

    /// An INVENTORY_ADDED delivered at once (the flag 0x400) runs before the pool has the item's ability: the ability is
    /// given only after the raises (CALL 0x00631460 after CALL 0x00631415).
    #[test]
    fn on_item_added_0x006313a0_an_event_delivered_at_once_runs_before_the_ability_is_given() {
        let (mut w, _) = crate::test_support::world();
        let controlled = crate::game::party::selection::controlled(&w);
        w.get_mut(controlled).unwrap().script = "rec".into();
        let mut scripts = recorder();
        let potion = item(&mut w, ABILITY, "a");
        let party = w.party();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        assert!(f.with_flags(DELIVER_NOW, |f| f.move_into(potion, party)));
        let seen = digits(&f.log);
        assert!(seen.iter().any(|d| d == "0"), "{:?}", f.log);
        assert!(!seen.iter().any(|d| d == "1"), "{:?}", f.log);
        drop(f);
        assert!(has(&w, controlled, ABILITY));
    }

    /// Fixture: a base item that stacks.
    const STACKING: i32 = 2;

    /// Fixture: `STACKING`'s bitm_base StackSize.
    const STACK_SIZE: i32 = 99;

    /// bitm_base where `STACKING` alone stacks.
    struct Stacks;

    impl Data for Stacks {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == BITM_BASE && column.eq_ignore_ascii_case("StackSize")).then_some(if row == STACKING {
                STACK_SIZE
            } else {
                1
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The function acts on the item it is given, and `ItemLocation::Add` (0x00762240) gives it the stack an item merged
    /// whole onto (the move's item, pushed at 0x00762589) after destroying the arriving one (0x00762354, 0x007624B0):
    /// INVENTORY_ADDED's object 0 and the newly-acquired mark are the surviving stack's.
    #[test]
    fn on_item_added_0x006313a0_is_told_of_the_stack_a_merged_item_went_onto() {
        let (mut w, _) = crate::test_support::world();
        let (party, controlled) = (w.party(), crate::game::party::selection::controlled(&w));
        let stack_of = |w: &mut World, size: i32| {
            let i = item(w, NO_ITEM_ABILITY, "p");
            let data = w.get_mut(i).unwrap().item.as_mut().unwrap();
            data.base_item = STACKING;
            data.stack = size;
            i
        };
        let add = |w: &mut World, i: u32, bits: u32| {
            let mut f = Functions::new(w);
            f.data = Some(&Stacks);
            assert!(f.with_flags(bits, |f| f.move_into(i, party)));
        };
        let (held, arriving) = (stack_of(&mut w, 3), stack_of(&mut w, 2));
        add(&mut w, held, NO_EVENTS | NO_NEW_MARK);
        assert!(!newly_acquired(&w, held));
        add(&mut w, arriving, 0);
        assert!(w.get(arriving).is_none());
        assert_eq!(w.get(held).unwrap().item.as_ref().unwrap().stack, 5);
        assert_eq!(added(&mut w), [(party, held), (controlled, held)]);
        assert!(newly_acquired(&w, held));
    }

    /// A world with a chest in its own area: (world, chest).
    fn chest() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        (w, chest)
    }

    /// A `STACKING` item of `size`, tagged "p", no one's.
    fn loose_stack(w: &mut World, size: i32) -> u32 {
        let i = item(w, NO_ITEM_ABILITY, "p");
        let data = w.get_mut(i).unwrap().item.as_mut().unwrap();
        data.base_item = STACKING;
        data.stack = size;
        i
    }

    /// A `STACKING` item of `size` in `holder`'s list, last.
    fn held_stack(w: &mut World, holder: u32, size: i32) -> u32 {
        let i = loose_stack(w, size);
        w.get_mut(i).unwrap().item.as_mut().unwrap().owner = holder;
        w.get_mut(holder).unwrap().inventory.push(i);
        i
    }

    fn size(w: &World, i: u32) -> i32 {
        w.get(i).unwrap().item.as_ref().unwrap().stack
    }

    /// `ItemLocation::Add`'s merge (0x00762240) of `item` onto `to`'s stacks, each through `MergeStack` (0x00755D10).
    fn merge(w: &mut World, to: u32, item: u32) -> bool {
        let mut f = Functions::new(w);
        f.data = Some(&Stacks);
        f.merge_onto_stacks(to, item)
    }

    /// `CanStack` is asked of the arriving item with the stack in place pushed (0x00755D1C..0x00755D1F), so its
    /// size-below-maximum test is the stack's: an arriving item already at its maximum still fills a stack with room.
    #[test]
    fn merge_stack_0x00755d10_takes_a_full_arriving_item_onto_a_stack_with_room() {
        let (mut w, chest) = chest();
        let held = held_stack(&mut w, chest, 4);
        let arriving = loose_stack(&mut w, STACK_SIZE);
        assert!(!merge(&mut w, chest, arriving));
        assert_eq!(size(&w, held), STACK_SIZE);
        assert_eq!(size(&w, arriving), 4);
    }

    /// A stack in place at its maximum fails `CanStack` (its size not below StackSize, 0x00755CE6): it is passed over, and
    /// the walk merges onto the next stack that has room.
    #[test]
    fn merge_stack_0x00755d10_passes_over_a_full_stack() {
        let (mut w, chest) = chest();
        let full = held_stack(&mut w, chest, STACK_SIZE);
        let arriving = loose_stack(&mut w, 3);
        assert!(!merge(&mut w, chest, arriving));
        assert_eq!((size(&w, full), size(&w, arriving)), (STACK_SIZE, 3));
        let room = held_stack(&mut w, chest, 5);
        assert!(merge(&mut w, chest, arriving));
        assert_eq!((size(&w, full), size(&w, room)), (STACK_SIZE, 8));
    }

    /// Items `CanStack` finds unlike (`CanMergeWith` 0x00755A70, here the tag) are not merged: both stay as they were.
    #[test]
    fn merge_stack_0x00755d10_leaves_items_that_do_not_stack_together() {
        let (mut w, chest) = chest();
        let held = held_stack(&mut w, chest, 3);
        let arriving = loose_stack(&mut w, 4);
        w.get_mut(arriving).unwrap().tag = "q".into();
        assert!(!merge(&mut w, chest, arriving));
        assert_eq!((size(&w, held), size(&w, arriving)), (3, 4));
    }

    /// An infinite stack in place (+0x650, 0x00755D2E) takes the arriving item whole and is not changed (0x00755D39).
    #[test]
    fn merge_stack_0x00755d10_an_infinite_stack_takes_the_item_and_stays_as_it_was() {
        let (mut w, chest) = chest();
        let held = held_stack(&mut w, chest, 3);
        w.get_mut(held).unwrap().item.as_mut().unwrap().props.infinite = true;
        let arriving = loose_stack(&mut w, 4);
        assert!(merge(&mut w, chest, arriving));
        assert_eq!(size(&w, held), 3);
    }

    /// Where the sum is no more than StackSize (`JLE` at 0x00755DD2) the stack becomes the sum and the item is used up.
    #[test]
    fn merge_stack_0x00755d10_a_stack_the_sum_fits_takes_the_item_whole() {
        let (mut w, chest) = chest();
        let held = held_stack(&mut w, chest, 3);
        let arriving = loose_stack(&mut w, 4);
        assert!(merge(&mut w, chest, arriving));
        assert_eq!(size(&w, held), 7);
        let exact = loose_stack(&mut w, STACK_SIZE - 7);
        assert!(merge(&mut w, chest, exact));
        assert_eq!(size(&w, held), STACK_SIZE);
    }

    /// Past StackSize the stack is filled to it and the arriving item keeps `sum - StackSize` (0x00755DD4..0x00755E04),
    /// answering false: `Add`'s walk (0x00762484) goes on to the next stack with what is left.
    #[test]
    fn merge_stack_0x00755d10_fills_a_stack_and_leaves_the_rest_on_the_item() {
        let (mut w, chest) = chest();
        let first = held_stack(&mut w, chest, STACK_SIZE - 2);
        let arriving = loose_stack(&mut w, 5);
        assert!(!merge(&mut w, chest, arriving));
        assert_eq!((size(&w, first), size(&w, arriving)), (STACK_SIZE, 3));
        let second = held_stack(&mut w, chest, 1);
        w.get_mut(first).unwrap().item.as_mut().unwrap().stack = STACK_SIZE - 1;
        assert!(merge(&mut w, chest, arriving));
        assert_eq!((size(&w, first), size(&w, second)), (STACK_SIZE, 3));
    }

    /// `ItemLocation::Add` (0x00762240) of a loose item into `to`, as a move reaches it, with bitm_base given and the global
    /// flags `bits` (and 0x10, so no room test refuses it) held.
    fn add_to(w: &mut World, to: u32, item: u32, bits: u32) {
        let mut f = Functions::new(w);
        f.data = Some(&Stacks);
        assert!(f.with_flags(bits | NO_CAN_ADD, |f| f.move_into(item, to)));
    }

    /// A stack the arriving item fits on takes it whole (`MergeStack` true at 0x00762343): the item is destroyed (slot 0x198
    /// with 0, 0x00762354) and the list keeps its one entry.
    #[test]
    fn item_location_add_0x00762240_an_item_merged_whole_is_destroyed() {
        let (mut w, chest) = chest();
        let held = held_stack(&mut w, chest, 3);
        let arriving = loose_stack(&mut w, 4);
        add_to(&mut w, chest, arriving, 0);
        assert!(w.get(arriving).is_none(), "used up");
        assert_eq!(size(&w, held), 7);
        assert_eq!(w.get(chest).unwrap().inventory, [held]);
    }

    /// `MergeStack` fills a stack to its maximum only (JZ at 0x0076248B back to the walk): what no stack takes is placed as
    /// the item's own entry, with what is left.
    #[test]
    fn item_location_add_0x00762240_places_what_the_stacks_do_not_take() {
        let (mut w, chest) = chest();
        let held = held_stack(&mut w, chest, STACK_SIZE - 2);
        let arriving = loose_stack(&mut w, 5);
        add_to(&mut w, chest, arriving, 0);
        assert_eq!(size(&w, held), STACK_SIZE);
        assert_eq!(size(&w, arriving), 3);
        assert!(
            w.get(chest).unwrap().inventory.contains(&arriving),
            "the rest is its own entry"
        );
        assert_eq!(w.get(chest).unwrap().inventory.len(), 2);
    }

    /// Bit 0 of the global item flags ([`NO_MERGE`], the test at 0x0076231D) skips both merges: the item is its own entry,
    /// beside the stack it could have joined, both sizes as they were.
    #[test]
    fn item_location_add_0x00762240_flag_bit_0_places_the_item_unmerged() {
        let (mut w, chest) = chest();
        let held = held_stack(&mut w, chest, 3);
        let arriving = loose_stack(&mut w, 4);
        add_to(&mut w, chest, arriving, NO_MERGE);
        assert_eq!((size(&w, held), size(&w, arriving)), (3, 4));
        assert_eq!(w.get(chest).unwrap().inventory.len(), 2);
    }

    /// The walk skips the entry whose index is the arriving item's own id (0x0076246B): an item already in the list,
    /// with room, is not merged onto itself.
    #[test]
    fn item_location_add_0x00762240_never_merges_an_item_onto_itself() {
        let (mut w, chest) = chest();
        let held = held_stack(&mut w, chest, 3);
        assert!(!merge(&mut w, chest, held));
        assert_eq!(size(&w, held), 3);
        assert_eq!(w.get(chest).unwrap().inventory, [held]);
    }

    /// The merge walks the iterator of the location the add runs on (0x007623F9): in a creature's `Inventory` the list of
    /// the item's kind (`Inventory::FindLocationFor` 0x0073F710), so a plain stack never merges onto a plot item's, nor a plot
    /// item onto a plain one's.
    #[test]
    fn item_location_add_0x00762240_merges_within_the_items_own_inventory_list() {
        let (mut w, chest) = chest();
        let area = w.get(chest).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let plot = held_stack(&mut w, c, 3);
        w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
        let plain = loose_stack(&mut w, 4);
        add_to(&mut w, c, plain, 0);
        assert!(w.get(plain).is_some(), "not merged onto the plot stack");
        assert_eq!(size(&w, plot), 3);
        let plot_arriving = loose_stack(&mut w, 2);
        w.get_mut(plot_arriving).unwrap().item.as_mut().unwrap().plot = true;
        add_to(&mut w, c, plot_arriving, 0);
        assert!(w.get(plot_arriving).is_none(), "merged onto the plot stack");
        assert_eq!((size(&w, plot), size(&w, plain)), (5, 4), "the plain stack untouched");
    }

    /// A chest whose list takes one entry and holds it: a stack two short of its maximum. (world, chest, the stack).
    fn full_chest() -> (World, u32, u32) {
        let (mut w, chest) = chest();
        w.get_mut(chest)
            .unwrap()
            .state
            .insert(crate::game::items::list_item_location::MAX_SLOTS, 1);
        let held = held_stack(&mut w, chest, STACK_SIZE - 2);
        (w, chest, held)
    }

    /// The items INVENTORY_ADDED is queued with.
    fn added_items(w: &World) -> Vec<u32> {
        w.pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == EVENT_INVENTORY_ADDED)
            .flat_map(|(_, q)| q.event.objects.clone())
            .collect()
    }

    /// What is left after a partial merge goes back through `TryAddItem` (0x007623A4), whose `CanAddChecked` (0x007611A0)
    /// is asked again with no stack to take it: a list with no room refuses the rest. The stack stays filled, the rest is
    /// in no holder, the move is not done, and the add's tail is not reached (0x007625AD): no INVENTORY_ADDED.
    #[test]
    fn item_location_add_0x00762240_a_full_list_refuses_the_rest_of_a_partial_merge() {
        let (mut w, chest, held) = full_chest();
        let arriving = loose_stack(&mut w, 5);
        {
            let mut f = Functions::new(&mut w);
            f.data = Some(&Stacks);
            assert!(!f.move_into(arriving, chest), "the move is not done");
        }
        assert_eq!((size(&w, held), size(&w, arriving)), (STACK_SIZE, 3));
        assert_eq!(w.get(chest).unwrap().inventory, [held]);
        assert_eq!(w.get(arriving).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(added_items(&w).is_empty(), "the owner is told nothing");
    }

    /// Flag 0x10 ([`NO_CAN_ADD`]) passes `ListItemLocation::CanAdd` (0x007CA890) at once, so the rest of a partial merge is
    /// placed even in a full list, and the owner is told of it.
    #[test]
    fn item_location_add_0x00762240_flag_0x10_places_the_rest_in_a_full_list() {
        let (mut w, chest, held) = full_chest();
        let arriving = loose_stack(&mut w, 5);
        add_to(&mut w, chest, arriving, 0);
        assert_eq!((size(&w, held), size(&w, arriving)), (STACK_SIZE, 3));
        assert_eq!(w.get(chest).unwrap().inventory.len(), 2);
        assert_eq!(w.get(arriving).unwrap().item.as_ref().unwrap().owner, chest);
        assert_eq!(added_items(&w), [arriving]);
    }

    /// The owner's OnItemAdded is given the move's item (pushed at 0x00762589): the stack that took the last of an item
    /// merged whole (0x00762356, 0x007624B2), not the item destroyed; the item itself where it is placed.
    #[test]
    fn item_location_add_0x00762240_tells_the_owner_of_the_stack_that_took_the_item() {
        let (mut w, chest) = chest();
        let held = held_stack(&mut w, chest, 3);
        let arriving = loose_stack(&mut w, 4);
        add_to(&mut w, chest, arriving, 0);
        assert_eq!(added_items(&w), [held]);
        let unlike = loose_stack(&mut w, 2);
        w.get_mut(unlike).unwrap().tag = "q".into();
        add_to(&mut w, chest, unlike, 0);
        assert_eq!(added_items(&w), [held, unlike]);
    }

    /// `CCItem::CopyFrom` (0x007589D0) of `source`, through [`Functions::copy_from`], with bitm_base given.
    fn copied_from(w: &mut World, source: u32) -> u32 {
        let mut f = Functions::new(w);
        f.data = Some(&Stacks);
        f.copy_from(source).unwrap()
    }

    fn record(w: &World, i: u32) -> &ItemData {
        w.get(i).unwrap().item.as_ref().unwrap()
    }

    /// The tag (+0xB8, 0x00758A42), the name (+0xD4, 0x00758A70), the resref (+0x1CC, 0x00758A82) and the event script
    /// (+0x1E8, 0x00758B7A) are the source's.
    #[test]
    fn copy_from_0x007589d0_takes_the_tag_name_resref_and_script() {
        let (mut w, _) = chest();
        let source = item(&mut w, NO_ITEM_ABILITY, "t");
        let o = w.get_mut(source).unwrap();
        o.resref = "res".into();
        o.script = "itm_ev".into();
        o.strings.insert("name", "Blade".into());
        let c = copied_from(&mut w, source);
        assert_ne!(c, source);
        let (a, b) = (w.get(source).unwrap(), w.get(c).unwrap());
        assert_eq!(b.kind, ObjectType::Item);
        assert_eq!(
            (&b.tag, &b.resref, &b.script, &b.strings),
            (&a.tag, &a.resref, &a.script, &a.strings)
        );
    }

    /// Both callers pass 0 as the second argument, so `ScriptVarTable::CopyFrom` is skipped (`CMP [ESP+0x3C], 1` at
    /// 0x00758A87): the copy has none of the source's script variables.
    #[test]
    fn copy_from_0x007589d0_copies_no_script_variables() {
        let (mut w, _) = chest();
        let source = item(&mut w, NO_ITEM_ABILITY, "t");
        let o = w.get_mut(source).unwrap();
        o.locals.ints.insert("x".into(), 1);
        o.locals.strings.insert("s".into(), "v".into());
        let c = copied_from(&mut w, source);
        let l = &w.get(c).unwrap().locals;
        assert!(l.ints.get("x").is_none());
        assert!(l.strings.get("s").is_none());
        assert_eq!(w.get(source).unwrap().locals.ints.get("x"), Some(&1));
    }

    /// Only the effects whose invalid word (+0x48) is 0 are copied (0x00758B19..0x00758B52), in their order.
    #[test]
    fn copy_from_0x007589d0_copies_only_the_valid_effects() {
        let (mut w, _) = chest();
        let source = item(&mut w, NO_ITEM_ABILITY, "t");
        w.get_mut(source).unwrap().effects = [(1, false), (2, true), (3, false)]
            .map(|(id, invalid)| crate::game::effects::EffectData {
                id,
                invalid,
                ..Default::default()
            })
            .into_iter()
            .collect();
        let c = copied_from(&mut w, source);
        let ids: Vec<i32> = w.get(c).unwrap().effects.iter().map(|e| e.id).collect();
        assert_eq!(ids, [1, 3]);
    }

    /// The copy is held by no one (+0x4A8 -1 at 0x00758B7F, +0x4E8 0 at 0x00758C28): it is in no inventory, and the source
    /// stays where it was.
    #[test]
    fn copy_from_0x007589d0_makes_an_item_no_one_holds() {
        let (mut w, chest) = chest();
        let source = held_stack(&mut w, chest, 5);
        let c = copied_from(&mut w, source);
        assert_eq!(record(&w, c).owner, OBJECT_INVALID);
        assert_eq!(w.get(chest).unwrap().inventory, [source]);
        assert_eq!(record(&w, source).owner, chest);
        assert_eq!(size(&w, source), 5);
    }

    /// The item's attributes are the source's: plot (+0x2C4), droppable and stealable (+0x4B0, +0x4B1), the base item
    /// (slot 4 at 0x00758C40), the stack (slot 0x1CC at 0x00758C58), the material (0x00756540 at 0x00758C68), damaged
    /// (+0x5E0), newly acquired (+0x620), irremovable (+0x630), indestructible (+0x640), infinite (+0x650), the ability
    /// (+0x660), the base cost (+0x5B8), the trade state (+0x5C0), InvSubgroup (+0x5BC) and the property lists (+0x680, +0x69C).
    #[test]
    fn copy_from_0x007589d0_takes_the_items_attributes() {
        let (mut w, _) = chest();
        let source = loose_stack(&mut w, 7);
        let d = w.get_mut(source).unwrap().item.as_mut().unwrap();
        d.plot = true;
        d.droppable = true;
        d.stealable = true;
        d.material = 4;
        d.damaged = true;
        d.newly_acquired = true;
        d.irremovable = true;
        d.indestructible = true;
        d.props.infinite = true;
        d.ability = 12;
        d.base_cost = 30;
        d.trade = 2;
        d.sub_group = 6;
        d.props.properties = vec![5, 6];
        d.props.powers = vec![2, 3];
        // The material progression (+0x50C, 0x00758C82), unique (+0x610, 0x00758CEE) and the recipe (+0x670, 0x00758C07).
        d.material_progress = 3;
        d.unique = true;
        d.props.crafting_recipe = 9;
        let c = copied_from(&mut w, source);
        let (a, b) = (record(&w, source), record(&w, c));
        assert_eq!((b.material_progress, b.unique, b.props.crafting_recipe), (3, true, 9));
        assert_eq!(
            (b.plot, b.droppable, b.stealable, b.base_item, b.stack, b.material),
            (a.plot, a.droppable, a.stealable, a.base_item, a.stack, a.material)
        );
        assert_eq!(
            (
                b.damaged,
                b.newly_acquired,
                b.irremovable,
                b.indestructible,
                b.props.infinite
            ),
            (
                a.damaged,
                a.newly_acquired,
                a.irremovable,
                a.indestructible,
                a.props.infinite
            )
        );
        assert_eq!(
            (b.ability, b.base_cost, b.trade, b.sub_group),
            (a.ability, a.base_cost, a.trade, a.sub_group)
        );
        assert_eq!(
            (&b.props.properties, &b.props.powers),
            (&a.props.properties, &a.props.powers)
        );
    }

    /// The value (+0x5A8) is copied at 0x00758DDC, after the material's setter has counted it (0x00758C68): the copy's
    /// value is the source's as it stands, not what its base cost would count to.
    #[test]
    fn copy_from_0x007589d0_keeps_the_sources_value_as_it_stands() {
        let (mut w, _) = chest();
        let source = item(&mut w, NO_ITEM_ABILITY, "t");
        let d = w.get_mut(source).unwrap().item.as_mut().unwrap();
        d.base_cost = 10;
        d.value = 777;
        let c = copied_from(&mut w, source);
        assert_eq!(record(&w, c).value, 777);
    }

    /// No rune is copied: the copy's rune slots are sized by the material's setter for the copy, whose script variables are
    /// empty, so it has none; the source keeps its rune.
    #[test]
    fn copy_from_0x007589d0_carries_no_rune() {
        let (mut w, _) = chest();
        let source = item(&mut w, NO_ITEM_ABILITY, "t");
        let rune = item(&mut w, NO_ITEM_ABILITY, "rune");
        let o = w.get_mut(source).unwrap();
        o.locals.ints.insert(crate::game::items::runes::RUNE_ENABLED.into(), 1);
        o.item.as_mut().unwrap().runes = vec![rune, OBJECT_INVALID];
        let c = copied_from(&mut w, source);
        assert!(record(&w, c).runes.is_empty());
        assert_eq!(record(&w, source).runes, [rune, OBJECT_INVALID]);
        assert!(w.get(rune).is_some());
    }

    /// The kept effect ids (+0x6B8) and the visual ids (+0x6C8) are cleared and filled with -1 to the properties' count
    /// (0x00758EB3..0x00758FA3), whatever the source's hold.
    #[test]
    fn copy_from_0x007589d0_gives_each_property_no_kept_effect_or_visual() {
        let (mut w, _) = chest();
        let source = item(&mut w, NO_ITEM_ABILITY, "t");
        let d = w.get_mut(source).unwrap().item.as_mut().unwrap();
        d.props.properties = vec![5, 6];
        d.props.powers = vec![1, 1];
        d.props.property_effects = vec![900, 901];
        d.property_vfx.effects = vec![70, 71];
        let c = copied_from(&mut w, source);
        let b = record(&w, c);
        assert_eq!(b.props.property_effects, [-1, -1]);
        assert_eq!(b.property_vfx.effects, [-1, -1]);
        assert_eq!(record(&w, source).props.property_effects, [900, 901]);
    }

    /// Made ammunition (+0x5D0) and the reservations (+0x6EC) are the copy constructor's (false, empty, 0x00756DA0), not
    /// copied.
    #[test]
    fn copy_from_0x007589d0_is_not_made_ammunition_and_holds_no_reservation() {
        let (mut w, _) = chest();
        let source = item(&mut w, NO_ITEM_ABILITY, "t");
        let d = w.get_mut(source).unwrap().item.as_mut().unwrap();
        d.made = true;
        d.reservations = vec![42];
        let c = copied_from(&mut w, source);
        assert!(!record(&w, c).made);
        assert!(record(&w, c).reservations.is_empty());
    }

    /// `CCItem::SplitOff` (0x00759740) of `n` from `item`, through [`Functions::split_off`], with bitm_base given.
    fn split(w: &mut World, item: u32, n: i32) -> Option<u32> {
        let mut f = Functions::new(w);
        f.data = Some(&Stacks);
        f.split_off(item, n)
    }

    /// A `STACKING` item of `size` with its infinite flag (+0x650) set, in `holder`'s list.
    fn infinite_stack(w: &mut World, holder: u32, size: i32) -> u32 {
        let i = held_stack(w, holder, size);
        w.get_mut(i).unwrap().item.as_mut().unwrap().props.infinite = true;
        i
    }

    /// The infinite flag set (0x0075976D), the copy's size is n (`SetStackSize(n)` at 0x007597C2) with no test of n against
    /// the stack: below it, at it and beyond it, and beyond the base item's StackSize.
    #[test]
    fn split_off_0x00759740_gives_an_infinite_item_one_copy_of_n_whatever_its_stack() {
        for n in [1, 3, 5, 250] {
            let (mut w, chest) = chest();
            let source = infinite_stack(&mut w, chest, 5);
            let c = split(&mut w, source, n).unwrap();
            assert_ne!(c, source, "n {n}");
            assert_eq!(size(&w, c), n, "n {n}");
        }
    }

    /// The infinite path (0x00759776..0x007597CF) sets the copy's size only: the original keeps its stack.
    #[test]
    fn split_off_0x00759740_leaves_an_infinite_items_stack_as_it_was() {
        for n in [2, 5, 250] {
            let (mut w, chest) = chest();
            let source = infinite_stack(&mut w, chest, 5);
            split(&mut w, source, n).unwrap();
            assert_eq!(size(&w, source), 5, "n {n}");
            assert!(w.get(chest).unwrap().inventory.contains(&source), "n {n}");
        }
    }

    /// A finite item with 0 < n < its stack: the original is set to its stack less n (0x0075982C..0x0075983E), the copy to
    /// n (0x00759848..0x0075984B).
    #[test]
    fn split_off_0x00759740_splits_n_off_a_finite_stack() {
        for n in [1, 4, 9] {
            let (mut w, chest) = chest();
            let source = held_stack(&mut w, chest, 10);
            let c = split(&mut w, source, n).unwrap();
            assert_ne!(c, source, "n {n}");
            assert_eq!((size(&w, source), size(&w, c)), (10 - n, n), "n {n}");
        }
    }

    /// A finite item with n <= 0 (`JLE` at 0x007597DA) or n at or above its stack (`JGE` at 0x007597EB) gives nothing
    /// (0x0075985A) and is left as it was; no item is made.
    #[test]
    fn split_off_0x00759740_gives_nothing_for_a_count_outside_a_finite_stack() {
        for n in [-1, 0, 10, 11] {
            let (mut w, chest) = chest();
            let source = held_stack(&mut w, chest, 10);
            let before = w.get(chest).unwrap().inventory.clone();
            assert_eq!(split(&mut w, source, n), None, "n {n}");
            assert_eq!(size(&w, source), 10, "n {n}");
            assert_eq!(w.get(chest).unwrap().inventory, before, "n {n}");
        }
    }

    /// The copy is `CopyFrom(source, 0)` (0x007597AE, 0x00759825): an object of its own with none of the source's script
    /// variables or runes, on both paths; the source keeps its own.
    #[test]
    fn split_off_0x00759740_copies_no_script_variables_or_runes() {
        for infinite in [false, true] {
            let (mut w, chest) = chest();
            let source = held_stack(&mut w, chest, 10);
            let rune = item(&mut w, NO_ITEM_ABILITY, "rune");
            let o = w.get_mut(source).unwrap();
            o.locals.ints.insert("x".into(), 1);
            o.locals.ints.insert(crate::game::items::runes::RUNE_ENABLED.into(), 1);
            let d = o.item.as_mut().unwrap();
            d.runes = vec![rune];
            d.props.infinite = infinite;
            let c = split(&mut w, source, 3).unwrap();
            assert_ne!(c, source);
            assert!(w.get(c).unwrap().locals.ints.get("x").is_none(), "infinite {infinite}");
            assert!(record(&w, c).runes.is_empty(), "infinite {infinite}");
            assert_eq!(w.get(source).unwrap().locals.ints.get("x"), Some(&1));
            assert_eq!(record(&w, source).runes, [rune]);
        }
    }

    /// The copy keeps the source's item data through `CCItem_copy` and `CopyFrom` (0x00756DA0, 0x007589D0): its base item,
    /// its trade state and its infinite flag, so the copy of an infinite item is itself infinite.
    #[test]
    fn split_off_0x00759740_copy_keeps_the_base_item_trade_state_and_infinite_flag() {
        for infinite in [false, true] {
            let (mut w, chest) = chest();
            let source = held_stack(&mut w, chest, 10);
            let d = w.get_mut(source).unwrap().item.as_mut().unwrap();
            d.props.infinite = infinite;
            d.trade = 2;
            let c = split(&mut w, source, 3).unwrap();
            let b = record(&w, c);
            assert_eq!((b.base_item, b.trade, b.props.infinite), (STACKING, 2, infinite));
        }
    }

    /// `ItemLocation::Remove` (0x007619E0) of `n` of `item`, as `ForScript_RemoveItem` reaches it, the taken item destroyed:
    /// [`Functions::remove_item`] with bitm_base given. Answers the count removed.
    fn remove(w: &mut World, item: u32, n: i32) -> i32 {
        let mut f = Functions::new(w);
        f.data = Some(&Stacks);
        f.remove_item(item, n)
    }

    /// 0 < n < the stack (`TEST EBX` 0x00761AA5, `CMP EBX, EAX` 0x00761AA7): `SplitOff(n)` (0x00761AAE) takes n off, the
    /// original staying in its holder with the rest; the count answered is n (+0x34 at 0x00761B06).
    #[test]
    fn remove_0x007619e0_splits_a_count_below_the_stack_off_it() {
        for n in [1, 4, 9] {
            let (mut w, chest) = chest();
            let i = held_stack(&mut w, chest, 10);
            assert_eq!(remove(&mut w, i, n), n, "n {n}");
            assert_eq!(size(&w, i), 10 - n, "n {n}");
            assert_eq!(
                w.get(chest).unwrap().inventory,
                [i],
                "n {n}: the copy is gone, the stack stays"
            );
        }
    }

    /// -1 or a count above the stack is clamped to it (0x00761AA1); at the stack the whole item is taken (`JGE` 0x00761AA9,
    /// the location's +0x3c at 0x00761AC5) and the count answered is the stack.
    #[test]
    fn remove_0x007619e0_takes_the_whole_item_for_minus_one_or_the_stack_or_more() {
        for n in [-1, 10, 11, 500] {
            let (mut w, chest) = chest();
            let i = held_stack(&mut w, chest, 10);
            assert_eq!(remove(&mut w, i, n), 10, "n {n}");
            assert!(w.get(i).is_none(), "n {n}");
            assert!(w.get(chest).unwrap().inventory.is_empty(), "n {n}");
        }
    }

    /// A count of 0 or a negative other than -1 is not clamped (only -1 is, `CMP EBX, -0x1` 0x00761A94) and is not above 0
    /// (`JLE` 0x00761AA5): the whole item is taken, never a split.
    #[test]
    fn remove_0x007619e0_takes_the_whole_item_for_a_count_of_zero_or_below() {
        for n in [0, -2, -10] {
            let (mut w, chest) = chest();
            let i = held_stack(&mut w, chest, 10);
            let before = w.ids();
            remove(&mut w, i, n);
            assert!(w.get(i).is_none(), "n {n}");
            assert!(w.get(chest).unwrap().inventory.is_empty(), "n {n}");
            assert!(w.ids().iter().all(|id| before.contains(id)), "n {n}: no copy made");
        }
    }

    /// An infinite item (+0x650, 0x00761A7F) counts as 0x7FFFFFFF (0x00761A88): any count above 0, its stack or more too, is
    /// a split-off copy, and the item stays in its holder with its stack as it was; -1 clamps to 0x7FFFFFFF and takes it whole.
    #[test]
    fn remove_0x007619e0_an_infinite_item_gives_a_copy_and_keeps_its_stack() {
        for n in [1, 5, 6, 500] {
            let (mut w, chest) = chest();
            let i = infinite_stack(&mut w, chest, 5);
            assert_eq!(remove(&mut w, i, n), n, "n {n}");
            assert_eq!(size(&w, i), 5, "n {n}");
            assert_eq!(w.get(chest).unwrap().inventory, [i], "n {n}");
        }
        let (mut w, chest) = chest();
        let i = infinite_stack(&mut w, chest, 5);
        remove(&mut w, i, -1);
        assert!(w.get(i).is_none());
    }

    /// The owner's possessor is told of the item in the move (+0x1c pushed at 0x00761B01, its slot +0x20 at 0x00761B04):
    /// INVENTORY_REMOVED names the split-off copy, not the stack left; for the whole item, the item itself.
    #[test]
    fn remove_0x007619e0_tells_the_owner_of_the_item_taken() {
        let (mut w, chest) = chest();
        let i = held_stack(&mut w, chest, 10);
        let _ = crate::test_support::events(&mut w);
        remove(&mut w, i, 3);
        let told = removed(&mut w);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].0, chest);
        assert_ne!(told[0].1, i, "the copy, not the stack");
        assert!(w.get(told[0].1).is_none(), "the copy is destroyed");
        remove(&mut w, i, -1);
        assert_eq!(removed(&mut w), [(chest, i)]);
    }

    /// No item (`JZ` 0x00761A34): the default move, nothing removed, no event.
    #[test]
    fn remove_0x007619e0_does_nothing_for_no_item() {
        let (mut w, chest) = chest();
        let i = held_stack(&mut w, chest, 10);
        let _ = crate::test_support::events(&mut w);
        assert_eq!(remove(&mut w, OBJECT_INVALID, -1), 0);
        assert_eq!(w.get(chest).unwrap().inventory, [i]);
        assert!(removed(&mut w).is_empty());
    }

    /// `ListItemLocation::FindLocationFor` (0x007CA5E0) of `item` among `to`'s list, with `Stacks` for bitm_base.
    fn place_for(w: &World, to: u32, item: u32) -> ListPlace {
        let records = ItemRecords {
            world: w,
            data: Some(&Stacks),
        };
        ListItemLocation::of(records, to, item).find_location_for(item)
    }

    /// A non-stacking item tagged `tag` in `holder`'s list, last, in stacking group `group`.
    fn held_item(w: &mut World, holder: u32, tag: &str, group: f32) -> u32 {
        let i = item(w, NO_ITEM_ABILITY, tag);
        let data = w.get_mut(i).unwrap().item.as_mut().unwrap();
        data.owner = holder;
        data.props.stacking_group = group;
        w.get_mut(holder).unwrap().inventory.push(i);
        i
    }

    fn set_group(w: &mut World, i: u32, group: f32) {
        w.get_mut(i).unwrap().item.as_mut().unwrap().props.stacking_group = group;
    }

    /// A stackable item (0x007CA60E) takes the location of the first entry in list order that `CanStack` (0x007CA61A)
    /// answers for: that entry's own (0x007CA623-0x007CA639), not a later one that would take it as well.
    #[test]
    fn find_location_for_0x007ca5e0_a_stackable_item_goes_onto_the_first_stack_that_takes_it() {
        let (mut w, chest) = chest();
        let unlike = held_stack(&mut w, chest, 3);
        w.get_mut(unlike).unwrap().tag = "q".into();
        let first = held_stack(&mut w, chest, 3);
        let _second = held_stack(&mut w, chest, 3);
        let arriving = loose_stack(&mut w, 2);
        assert_eq!(place_for(&w, chest, arriving), ListPlace::Stack(first));
    }

    /// A stack `CanStack` refuses because it is full (its size not below StackSize) is passed over (`JZ` 0x007CA621 to the
    /// next index): the walk goes on to the stack after it.
    #[test]
    fn find_location_for_0x007ca5e0_passes_over_a_full_stack() {
        let (mut w, chest) = chest();
        let _full = held_stack(&mut w, chest, STACK_SIZE);
        let room = held_stack(&mut w, chest, 5);
        let arriving = loose_stack(&mut w, 2);
        assert_eq!(place_for(&w, chest, arriving), ListPlace::Stack(room));
    }

    /// A stackable item is never put beside an alike entry: its branch asks `CanStack` alone (`JZ` 0x007CA618 picks the
    /// branch, `CanMergeWith` 0x007CA63C is the other's), so with only a full alike stack it goes to the end, in that
    /// last entry's group plus 1.
    #[test]
    fn find_location_for_0x007ca5e0_a_stackable_item_no_stack_takes_goes_to_the_end() {
        let (mut w, chest) = chest();
        let full = held_stack(&mut w, chest, STACK_SIZE);
        set_group(&mut w, full, 4.0);
        let arriving = loose_stack(&mut w, 2);
        assert_eq!(place_for(&w, chest, arriving), ListPlace::End { group: 5.0 });
    }

    /// An item that does not stack takes the first entry it `CanMergeWith` (0x007CA63C), at that entry's index and in
    /// its stacking group (location word 1, 0x007CA67D-0x007CA683), not a later alike one's.
    #[test]
    fn find_location_for_0x007ca5e0_a_non_stacking_item_goes_before_the_first_alike_entry() {
        let (mut w, chest) = chest();
        let _other = held_item(&mut w, chest, "b", 1.0);
        let first = held_item(&mut w, chest, "a", 3.0);
        let _later = held_item(&mut w, chest, "a", 7.0);
        let arriving = item(&mut w, NO_ITEM_ABILITY, "a");
        assert_eq!(
            place_for(&w, chest, arriving),
            ListPlace::Before {
                entry: first,
                group: 3.0
            }
        );
    }

    /// With no entry alike, the place is at the end (index `GetItemCount`, 0x007CA68F) in the last entry's group plus 1
    /// (0x007CA657-0x007CA667): the last's, not the highest.
    #[test]
    fn find_location_for_0x007ca5e0_with_no_match_goes_to_the_end_in_the_last_group_plus_1() {
        let (mut w, chest) = chest();
        held_item(&mut w, chest, "b", 8.0);
        held_item(&mut w, chest, "c", 5.0);
        let arriving = item(&mut w, NO_ITEM_ABILITY, "a");
        assert_eq!(place_for(&w, chest, arriving), ListPlace::End { group: 6.0 });
    }

    /// In an empty list (`JLE` 0x007CA5F6 to 0x007CA688) the place is the end, group 1, stackable or not.
    #[test]
    fn find_location_for_0x007ca5e0_in_an_empty_list_takes_group_1() {
        let (mut w, chest) = chest();
        let plain = item(&mut w, NO_ITEM_ABILITY, "a");
        let stack = loose_stack(&mut w, 2);
        assert_eq!(place_for(&w, chest, plain), ListPlace::End { group: 1.0 });
        assert_eq!(place_for(&w, chest, stack), ListPlace::End { group: 1.0 });
    }

    /// The walk (0x007CA600) has no test of the entry against the item: an item already in the list answers its own entry,
    /// beside itself if it does not stack, onto itself if it is a stack with room.
    #[test]
    fn find_location_for_0x007ca5e0_an_item_in_the_list_answers_its_own_entry() {
        let (mut w, chest) = chest();
        let plain = held_item(&mut w, chest, "a", 2.0);
        let stack = held_stack(&mut w, chest, 3);
        assert_eq!(
            place_for(&w, chest, plain),
            ListPlace::Before {
                entry: plain,
                group: 2.0
            }
        );
        assert_eq!(place_for(&w, chest, stack), ListPlace::Stack(stack));
    }

    /// Through `ItemLocation::Add` (0x00762240): a stackable item whose only alike stack is full merges nowhere and is placed
    /// at the end, after the other entries, not beside the full stack, in the last entry's group plus 1.
    #[test]
    fn find_location_for_0x007ca5e0_add_places_a_stack_no_stack_takes_at_the_end() {
        let (mut w, chest) = chest();
        let full = held_stack(&mut w, chest, STACK_SIZE);
        set_group(&mut w, full, 1.0);
        let other = held_item(&mut w, chest, "x", 4.0);
        let arriving = loose_stack(&mut w, 2);
        add_to(&mut w, chest, arriving, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        assert_eq!(w.get(chest).unwrap().inventory, [full, other, arriving]);
        assert_eq!(size(&w, arriving), 2);
        let group = w.get(arriving).unwrap().item.as_ref().unwrap().props.stacking_group;
        assert_eq!(group, 5.0);
    }

    /// `ListItemLocation::CanAdd` (0x007CA890) through the destination's check, `to` taking `item`, with `Stacks` for bitm_base
    /// and the global flags `bits` held.
    fn can_add_with(w: &mut World, to: u32, item: u32, bits: u32) -> bool {
        let mut f = Functions::new(w);
        f.data = Some(&Stacks);
        f.with_flags(bits, |f| f.can_add(to, item))
    }

    /// A chest whose list takes at most `max` entries.
    fn chest_of(max: i32) -> (World, u32) {
        let (mut w, chest) = chest();
        w.set_max_slots(chest, max);
        (w, chest)
    }

    /// Flag 0x10 ([`NO_CAN_ADD`], 0x007CA890) lets any item in at once: here a plain item into a full list.
    #[test]
    fn can_add_0x007ca890_flag_0x10_takes_any_item() {
        let (mut w, chest) = chest_of(1);
        held_item(&mut w, chest, "b", 1.0);
        let arriving = item(&mut w, NO_ITEM_ABILITY, "a");
        assert!(!can_add_with(&mut w, chest, arriving, 0));
        assert!(can_add_with(&mut w, chest, arriving, NO_CAN_ADD));
    }

    /// A list whose count is below its MaxItems (`JL` 0x007CA8C3) takes any item.
    #[test]
    fn can_add_0x007ca890_a_list_under_its_limit_takes_any_item() {
        let (mut w, chest) = chest_of(2);
        held_item(&mut w, chest, "b", 1.0);
        let arriving = item(&mut w, NO_ITEM_ABILITY, "a");
        assert!(can_add_with(&mut w, chest, arriving, 0));
    }

    /// A count at or past MaxItems (0x007CA8C3, 0x007CA8D1) refuses an item that stacks onto nothing.
    #[test]
    fn can_add_0x007ca890_a_list_at_or_past_its_limit_refuses_an_item() {
        let (mut w, chest) = chest_of(1);
        held_item(&mut w, chest, "b", 1.0);
        let arriving = item(&mut w, NO_ITEM_ABILITY, "a");
        assert!(!can_add_with(&mut w, chest, arriving, 0), "at the limit");
        held_item(&mut w, chest, "c", 2.0);
        assert!(!can_add_with(&mut w, chest, arriving, 0), "past it");
    }

    /// MaxItems [`NO_ITEM_LIMIT`] alone is no limit (`CMP EAX, -0x1` 0x007CA8CC): any count takes an item. Another negative
    /// limit leaves every count at or past it, so even an empty list refuses all but a stack that merges.
    #[test]
    fn can_add_0x007ca890_only_minus_1_is_no_limit() {
        let (mut w, chest) = chest_of(NO_ITEM_LIMIT);
        for tag in ["b", "c", "d"] {
            held_item(&mut w, chest, tag, 1.0);
        }
        let arriving = item(&mut w, NO_ITEM_ABILITY, "a");
        assert!(can_add_with(&mut w, chest, arriving, 0));

        let (mut w, chest) = chest_of(-2);
        let arriving = item(&mut w, NO_ITEM_ABILITY, "a");
        assert!(!can_add_with(&mut w, chest, arriving, 0), "an empty list with limit -2");
        held_stack(&mut w, chest, 3);
        let stack = loose_stack(&mut w, 2);
        assert!(can_add_with(&mut w, chest, stack, 0), "a stack that merges");
    }

    /// A full list still takes a stackable item (0x007CA8DD) that `CanStack` (0x007CA8F9) onto the entry at its location:
    /// true at 0x007CA902.
    #[test]
    fn can_add_0x007ca890_a_full_list_takes_a_stack_that_merges() {
        let (mut w, chest, _held) = full_chest();
        let arriving = loose_stack(&mut w, 5);
        assert!(can_add_with(&mut w, chest, arriving, 0));
    }

    /// A full list refuses a stackable item whose alike entry is full itself (`CanStack` false, `JZ` 0x007CA900), and one
    /// alike with nothing (an unlike tag).
    #[test]
    fn can_add_0x007ca890_a_full_list_refuses_a_stack_no_entry_takes() {
        let (mut w, chest) = chest_of(1);
        held_stack(&mut w, chest, STACK_SIZE);
        let arriving = loose_stack(&mut w, 2);
        assert!(!can_add_with(&mut w, chest, arriving, 0), "the alike stack is full");
        let (mut w, chest, _held) = full_chest();
        let unlike = loose_stack(&mut w, 2);
        w.get_mut(unlike).unwrap().tag = "q".into();
        assert!(!can_add_with(&mut w, chest, unlike, 0), "no alike stack");
    }

    /// The count is the backpack list's own (+0xC..+0x10): in an `Inventory` plot items are a location apart, so one held
    /// does not fill the backpack, and a plot item arriving at a full backpack is let through (`Inventory::CanAdd` 0x0073F600).
    #[test]
    fn can_add_0x007ca890_counts_only_the_backpack_list_in_an_inventory() {
        let (mut w, chest) = chest();
        let area = w.get(chest).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_max_slots(c, 1);
        let plot = held_item(&mut w, c, "p", 1.0);
        w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
        let plain = item(&mut w, NO_ITEM_ABILITY, "a");
        assert!(can_add_with(&mut w, c, plain, 0), "the plot item is not counted");
        held_item(&mut w, c, "b", 2.0);
        assert!(!can_add_with(&mut w, c, plain, 0), "the backpack is full");
        let plot_arriving = item(&mut w, NO_ITEM_ABILITY, "q");
        w.get_mut(plot_arriving).unwrap().item.as_mut().unwrap().plot = true;
        assert!(can_add_with(&mut w, c, plot_arriving, 0));
    }

    fn group_of(w: &World, i: u32) -> f32 {
        w.get(i).unwrap().item.as_ref().unwrap().props.stacking_group
    }

    /// `ListItemLocation::InsertItem` (0x007CAC30) puts the item at the location's index (InsertAt 0x007CAC46): beside an
    /// alike entry that is the entry's own index, so the item comes just before it and the entries from it on move down.
    #[test]
    fn insert_item_0x007cac30_puts_the_item_just_before_the_alike_entry() {
        let (mut w, chest) = chest();
        let x = held_item(&mut w, chest, "b", 1.0);
        let y = held_item(&mut w, chest, "a", 3.0);
        let z = held_item(&mut w, chest, "c", 5.0);
        let arriving = item(&mut w, NO_ITEM_ABILITY, "a");
        add_to(&mut w, chest, arriving, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        assert_eq!(w.get(chest).unwrap().inventory, [x, arriving, y, z]);
    }

    /// At the end-of-list index (`GetItemCount`, `FindLocationFor`'s place with no match) the item goes after every entry.
    #[test]
    fn insert_item_0x007cac30_at_the_count_puts_the_item_last() {
        let (mut w, chest) = chest();
        let x = held_item(&mut w, chest, "b", 1.0);
        let y = held_item(&mut w, chest, "c", 2.0);
        let arriving = item(&mut w, NO_ITEM_ABILITY, "a");
        add_to(&mut w, chest, arriving, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        assert_eq!(w.get(chest).unwrap().inventory, [x, y, arriving]);
    }

    /// With the merge skipped (flag bit 0, [`NO_MERGE`]) a stackable item's place is the stack's own location: it is
    /// inserted at that stack's index, just before it, in its group, and neither size changes.
    #[test]
    fn insert_item_0x007cac30_a_stack_place_unmerged_goes_just_before_the_stack() {
        let (mut w, chest) = chest();
        let other = held_item(&mut w, chest, "b", 1.0);
        let held = held_stack(&mut w, chest, 3);
        set_group(&mut w, held, 2.0);
        let arriving = loose_stack(&mut w, 4);
        add_to(&mut w, chest, arriving, NO_MERGE | NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        assert_eq!(w.get(chest).unwrap().inventory, [other, arriving, held]);
        assert_eq!((size(&w, held), size(&w, arriving)), (3, 4));
        assert_eq!(group_of(&w, arriving), 2.0);
    }

    /// The item's StackingGroupID (+0x600) is set to the location's word 1 (0x007CAC74-0x007CAC81), whatever it held: the
    /// alike entry's group beside it, the last entry's plus 1 at the end, 1 in an empty list.
    #[test]
    fn insert_item_0x007cac30_sets_the_items_group_to_the_locations() {
        let (mut w, chest) = chest();
        let first = item(&mut w, NO_ITEM_ABILITY, "a");
        set_group(&mut w, first, 9.0);
        add_to(&mut w, chest, first, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        assert_eq!(group_of(&w, first), 1.0, "an empty list's");
        held_item(&mut w, chest, "b", 6.0);
        let last = item(&mut w, NO_ITEM_ABILITY, "c");
        add_to(&mut w, chest, last, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        assert_eq!(group_of(&w, last), 7.0, "the last entry's plus 1");
        let beside = item(&mut w, NO_ITEM_ABILITY, "b");
        set_group(&mut w, beside, 2.0);
        add_to(&mut w, chest, beside, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
        assert_eq!(group_of(&w, beside), 6.0, "the alike entry's");
    }

    /// The count (+0x18, set from the array's length at 0x007CAC68) is one more after each insert, wherever it goes.
    #[test]
    fn insert_item_0x007cac30_grows_the_list_by_one() {
        let (mut w, chest) = chest();
        held_item(&mut w, chest, "b", 1.0);
        for tag in ["b", "c"] {
            let before = w.get(chest).unwrap().inventory.len();
            let arriving = item(&mut w, NO_ITEM_ABILITY, tag);
            add_to(&mut w, chest, arriving, NO_EVENTS | NO_ALERT | NO_NEW_MARK);
            assert_eq!(w.get(chest).unwrap().inventory.len(), before + 1, "{tag}");
        }
    }
}

#[cfg(test)]
/// `ScriptBackend::ForScript_RemoveItemsByTag` (0x007621E0): a move's items each asked their slot 0x198 with 0.
mod remove_items_by_tag_tests {
    use super::*;
    use crate::game::items::ItemTemplate;
    use crate::world::destroy::{DESTROY_EVENT, due_at};

    /// A chest in its own area and `n` items in it, each tagged "gem".
    fn chest_of(n: usize) -> (World, u32, Vec<u32>) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let gems = (0..n)
            .map(|_| {
                let gem = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
                let mut data = ItemData::of(&ItemTemplate::default());
                data.owner = chest;
                w.get_mut(gem).unwrap().item = Some(data);
                w.get_mut(chest).unwrap().inventory.push(gem);
                gem
            })
            .collect();
        (w, chest, gems)
    }

    /// The objects the queued events 0xB go to, in the queue's order.
    fn destroys(w: &World) -> Vec<u32> {
        w.pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.plain == Some(DESTROY_EVENT))
            .map(|(to, _)| to)
            .collect()
    }

    /// The slot 0x198 with 0 (PUSH 0x0 at 0x00762220, CALL EAX at 0x00762222): each item destroy-pending with one event 0xB
    /// due now, still there until it is delivered.
    #[test]
    fn for_script_remove_items_by_tag_0x007621e0_queues_each_items_destroy_now() {
        let (mut w, _, gems) = chest_of(2);
        Functions::new(&mut w).for_script_remove_items_by_tag(gems.clone());
        for &g in &gems {
            let o = w.get(g).expect("not destroyed before its event");
            assert!(o.destroy_pending);
            assert_eq!(due_at(&w, g), Some(w.now));
        }
        w.destroy_due();
        for &g in &gems {
            assert!(w.get(g).is_none(), "its event 0xB destroys it");
        }
    }

    /// The 0-delay destroy (`CCItem::ForScript_DestroyObject` 0x00752C90, its `ForScript_RemoveItem(item, -1)` at
    /// 0x00752CA7): an item of the move still held leaves its holder, held by no one, and the holder is told
    /// INVENTORY_REMOVED.
    #[test]
    fn for_script_remove_items_by_tag_0x007621e0_takes_a_held_item_out_of_its_holder() {
        let (mut w, chest, gems) = chest_of(1);
        Functions::new(&mut w).for_script_remove_items_by_tag(gems.clone());
        assert!(!w.get(chest).unwrap().inventory.contains(&gems[0]));
        assert_eq!(w.get(gems[0]).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
        let told: Vec<(u32, Vec<u32>)> = w
            .pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == EVENT_INVENTORY_REMOVED)
            .map(|(to, q)| (to, q.event.objects.clone()))
            .collect();
        assert_eq!(told, [(chest, vec![gems[0]])]);
    }

    /// The loop 0x007621E7..0x00762227: index 0 upward to the list's count, each item once and none skipped; the events
    /// 0xB queued in the move's order.
    #[test]
    fn for_script_remove_items_by_tag_0x007621e0_walks_the_move_in_order_once_each() {
        let (mut w, chest, gems) = chest_of(3);
        let moved = vec![gems[2], gems[0], gems[1]];
        Functions::new(&mut w).for_script_remove_items_by_tag(moved.clone());
        assert_eq!(destroys(&w), moved);
        assert!(w.get(chest).unwrap().inventory.is_empty(), "none skipped");
    }

    /// An empty move (the JZ at 0x007621EC, the JNC at 0x007621F8): nothing queued, nothing taken.
    #[test]
    fn for_script_remove_items_by_tag_0x007621e0_does_nothing_for_an_empty_move() {
        let (mut w, chest, gems) = chest_of(1);
        let before = w.pending_events().len();
        Functions::new(&mut w).for_script_remove_items_by_tag(Vec::new());
        assert_eq!(w.pending_events().len(), before);
        assert_eq!(w.get(chest).unwrap().inventory, gems);
        assert!(!w.get(gems[0]).unwrap().destroy_pending);
    }

    /// An item not destroyable is still taken out (0x00752CA7) and its event 0xB queued, but the event destroys nothing.
    #[test]
    fn for_script_remove_items_by_tag_0x007621e0_keeps_an_item_not_destroyable() {
        let (mut w, chest, gems) = chest_of(1);
        w.get_mut(gems[0]).unwrap().state.insert("destroyable", 0);
        Functions::new(&mut w).for_script_remove_items_by_tag(gems.clone());
        assert!(!w.get(chest).unwrap().inventory.contains(&gems[0]));
        assert_eq!(destroys(&w), gems);
        w.destroy_due();
        assert!(w.get(gems[0]).is_some(), "not destroyable: kept");
    }
}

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
