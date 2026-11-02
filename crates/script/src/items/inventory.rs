//! An item held: made from its template, put in and taken out of an owner's inventory, stacked, split, moved and
//! destroyed, and an owner's template items loaded.

use super::{
    BITM_BASE, ITEM_PROPERTIES, ItemData, MATERIAL_RULES, MATERIAL_TYPES, OPTION_BACKPACK, OPTION_EQUIPPED, STORED_FOR,
    TemplateItem,
};
use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;
use crate::world::ObjectType;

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
        self.base_column(item, "StackSize").unwrap_or(0)
    }

    /// Whether an item stacks (`IsStackable`, 0x00753C60, DAOLib dev/script_commands/items.md): not the engine's
    /// made ammunition (item +0x5D0, registered as DefaultAmmo), and its StackSize above 1.
    pub(crate) fn stacks(&self, item: u32) -> bool {
        self.world.get(item).is_some() && !self.is_made(item) && self.max_stack(item) > 1
    }

    /// An item's count where items are counted: its stack for one that stacks, else 1.
    pub(super) fn count_of(&self, item: u32) -> i32 {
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

    /// Makes an item from its template, held by no one; none where there is no such template.
    pub(crate) fn make_item(&mut self, resref: &str) -> Option<u32> {
        let resref = resref.to_ascii_lowercase();
        let resref = resref.strip_suffix(".uti").unwrap_or(&resref);
        let t = self.data?.item_template(resref)?;
        let tag = if t.tag.is_empty() { resref } else { &t.tag };
        let id = self.world.add(ObjectType::Item, tag, resref, OBJECT_INVALID, [0.0; 3]);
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
        let ammunition = data.m2da_int(BITM_BASE, "Type", i.base_item, "") == Some(7);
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
        let holder = self.world.pack_of(to);
        let Some(o) = self.world.get_mut(holder) else {
            return;
        };
        if !o.inventory.contains(&item) {
            o.inventory.push(item);
        }
        let (area, position) = self
            .world
            .get(to)
            .map_or((OBJECT_INVALID, [0.0; 3]), |o| (o.area, o.position));
        if let Some(o) = self.world.get_mut(item) {
            o.area = area;
            o.position = position;
            if let Some(i) = &mut o.item {
                i.owner = holder;
            }
        }
    }

    /// Takes an item off whoever holds it: out of its slot (what its stats added taken off) or
    /// its inventory. Answers the holder and the slot it was equipped in (of the active set),
    /// for the caller to raise UNEQUIP once the item is where it goes.
    pub(crate) fn detach(&mut self, item: u32) -> (u32, Option<i32>) {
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
        // A launcher taken off destroys its set's made ammunition (`Equipment` slot 22, 0x00797E20).
        if let Some(set) = set
            && self.base_column(item, "Ammo").unwrap_or(0) != 0
        {
            self.destroy_made_ammo(owner, set);
        }
        (owner, slot)
    }

    /// An item taken off whoever holds it (`take_item`: UNEQUIP, INVENTORY_REMOVED) and destroyed (the item's
    /// slot 0x198, which goes through `ForScript_RemoveItem` 0x00762100).
    pub(crate) fn remove_and_destroy(&mut self, item: u32) {
        self.take_item(item);
        self.world.destroy(item);
    }

    /// One entry of a template's item list made and added (the list loader 0x00761EC0, which a creature's backpack
    /// and a placeable's inventory share): the item as made from its `.uti`, with the entry's StackSize, Droppable and
    /// Stealable over it and, for a store's stock, its infinite flag set before the add; added through
    /// `Backpack::Add` (0x00762240), which merges it onto a stack that takes it (a template's three poultices are one
    /// stack of three). No INVENTORY_ADDED is raised: the loads run under the flag 0x2 (DAOLib dev/ITEMS.md, "A
    /// store's load"). The item made, or none where there is no such template; the item is gone where it merged.
    pub(crate) fn add_listed(&mut self, to: u32, entry: &TemplateItem, infinite: bool) -> Option<u32> {
        let Some(item) = self.make_item(&entry.resref) else {
            self.log.push(format!("no item {}", entry.resref));
            return None;
        };
        if let Some(i) = self.item_mut(item) {
            i.stack = entry.stack.max(1);
            i.droppable = entry.droppable;
            i.stealable = entry.stealable;
            i.props.infinite = infinite;
        }
        if self.merge_onto_stacks(to, item) {
            self.world.destroy(item);
        } else {
            self.put_in(to, item);
        }
        Some(item)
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
            self.add_listed(placeable, &entry, false);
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
        for entry in &items.equipped {
            // An item the slot refuses goes into the backpack. The exe does so only for the refusal reasons 0 and 2 of
            // 0x006AF630 and loses it for any other (ITEMS.md:18; the reason is not kept here, so every refusal
            // stores it: inferred).
            if let Some(item) = self.make_item(&entry.resref) {
                if let Some(i) = self.item_mut(item) {
                    i.stack = entry.stack.max(1);
                    i.droppable = entry.droppable;
                    i.stealable = entry.stealable;
                }
                if !self.equip(creature, item, entry.slot, entry.set) {
                    self.put_in(creature, item);
                }
            } else {
                self.log.push(format!("{template}: no item {}", entry.resref));
            }
        }
        if replace {
            for entry in &items.backpack {
                self.add_listed(creature, entry, false);
            }
        }
    }

    /// `CreateItemOnObject`: the items made into the target's inventory (a creature, placeable or
    /// store): a stackable one split by its maximum stack, an unstackable one as that many items;
    /// each tagged if a tag is given, and droppable as asked; each added as loot is (`add_item`), INVENTORY_ADDED
    /// queued for each placed one (copper onto the party becomes money, no item). The first item's id, or none.
    pub(crate) fn create_items(&mut self, resref: &str, target: u32, count: i32, tag: &str, droppable: bool) -> u32 {
        if count <= 0 || !self.possessor(target) {
            return OBJECT_INVALID;
        }
        let Some(first) = self.make_item(resref) else {
            return OBJECT_INVALID;
        };
        let most = self.base_column(first, "StackSize").unwrap_or(1).max(1);
        let stacks: Vec<i32> = if most > 1 {
            let mut s = vec![most; (count / most) as usize];
            if count % most != 0 {
                s.push(count % most);
            }
            s
        } else {
            vec![1; count as usize]
        };
        for (n, stack) in stacks.into_iter().enumerate() {
            let item = if n == 0 { Some(first) } else { self.make_item(resref) };
            let Some(item) = item else { continue };
            if let Some(o) = self.world.get_mut(item) {
                if !tag.is_empty() {
                    o.tag = tag.to_owned();
                }
                if let Some(i) = &mut o.item {
                    i.stack = stack;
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
        // The id the handler reads after the add (0x0067385E): for copper a freed item's, [I] its old id.
        first
    }

    /// The items an object holds: equipped (each weapon set's) and in its backpack, by
    /// `GET_ITEMS_OPTION_*`.
    pub(super) fn held(&self, o: u32, option: i32) -> Vec<u32> {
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

    pub(super) fn held_by_tag(&self, o: u32, tag: &str) -> Vec<u32> {
        self.held_by_tag_in(o, tag, 1)
    }

    /// The items with a tag an object holds, by `GET_ITEMS_OPTION_*`.
    pub(super) fn held_by_tag_in(&self, o: u32, tag: &str, option: i32) -> Vec<u32> {
        self.held(o, option)
            .into_iter()
            .filter(|i| self.world.get(*i).is_some_and(|i| i.tag.eq_ignore_ascii_case(tag)))
            .collect()
    }

    pub(super) fn is_placeable(&self, o: u32) -> bool {
        self.world.get(o).is_some_and(|o| o.kind == ObjectType::Placeable)
    }

    /// `CCObject::SetObjectInteractive(placeable, 1)`, as the stores do.
    pub(super) fn set_interactive(&mut self, o: u32) {
        if let Some(o) = self.world.get_mut(o) {
            o.state.insert("interactive", 1);
        }
    }

    /// A placeable's items noted (`STORED_FOR`) as stored for `owner`.
    pub(super) fn stored_in(&self, chest: u32, owner: i32) -> Vec<u32> {
        self.held(chest, OPTION_BACKPACK)
            .into_iter()
            .filter(|&i| {
                self.world
                    .get(i)
                    .is_some_and(|o| o.state.get(STORED_FOR) == Some(&owner))
            })
            .collect()
    }

    /// Takes `n` of an item from its holder and destroys what was taken (`RemoveItem`, 0x0066C400
    /// and the take 0x00762100: DAOLib dev/script_commands/inventory.md): 0 < n < its stack splits
    /// that many off as a copy (`split_off`, 0x00759740), which is taken (its holder's owner told: INVENTORY_REMOVED of the
    /// copy, as for a whole item, the common "taking" of inventory.md) and destroyed; any other n (-1, 0, -2, its stack or
    /// more) takes the whole item, which leaves its holder (INVENTORY_REMOVED queued) and is destroyed. Nothing for an
    /// item that is made ammunition (item +0x5D0, skipped by 0x00762100). Answers how many were removed.
    pub(crate) fn remove_item(&mut self, item: u32, n: i32) -> i32 {
        let Some(stack) = self.item(item).map(|i| i.stack) else {
            return 0;
        };
        if self.is_made(item) {
            return 0;
        }
        if n > 0 && n < stack {
            if let Some(copy) = self.split_off(item, n) {
                self.remove_and_destroy(copy);
            }
            return n;
        }
        self.remove_and_destroy(item);
        stack
    }

    /// `n` of an item as an item of its own (`0x00759740`, the copy the holder's `Backpack::Remove` 0x007619E0 splits off
    /// a stack, its only caller 0x00761AAE; DAOLib dev/script_commands/stores.md, "The split"): an item whose infinite
    /// flag (+0x650) is set gives ONE copy of size `n`, not clamped to the base item's StackSize and not chunked, the
    /// original left untouched; otherwise only for 0 < n < the stack a copy is made and the original's stack lowered by
    /// `n`, else None (the caller takes the whole item). The copy (0x007589D0) keeps the tag, names, droppable and
    /// stealable, base item, material, value, trade state, script variables, abilities, property lists and the infinite
    /// flag (the buy clears it), but not the wearer or the made-ammunition flag. The copy is put where the original is,
    /// silently, for the caller to move on.
    pub(crate) fn split_off(&mut self, item: u32, n: i32) -> Option<u32> {
        let o = self.world.get(item)?;
        let mut data = o.item.clone()?;
        let keep = data.props.infinite;
        if !keep && !(0 < n && n < data.stack) {
            return None;
        }
        let (tag, resref, script, locals, strings, effects) = (
            o.tag.clone(),
            o.resref.clone(),
            o.script.clone(),
            o.locals.clone(),
            o.strings.clone(),
            o.effects.clone(),
        );
        let trade = o.state.get(crate::store::TRADE).copied();
        let holder = data.owner;
        data.stack = n;
        data.owner = OBJECT_INVALID;
        data.applied.clear();
        // The copy's rune slots are new and empty, sized by its material (`CopyFrom` 0x007589D0 sets the material,
        // which sizes them, and copies no rune: 0x00756540); the runes stay with the original.
        data.runes.clear();
        let id = self
            .world
            .add(ObjectType::Item, &tag, &resref, OBJECT_INVALID, [0.0; 3]);
        let c = self.world.get_mut(id)?;
        c.item = Some(data);
        c.script = script;
        c.locals = locals;
        c.strings = strings;
        // The effect record's effects are copied (`CopyFrom` 0x007589D0, the item visual effects among them); the
        // exe copies only those whose +0x48 is 0, which is not read: every one is copied here (inferred).
        c.effects = effects;
        if let Some(t) = trade {
            c.state.insert(crate::store::TRADE, t);
        }
        self.fit_runes(id);
        if !keep && let Some(i) = self.item_mut(item) {
            i.stack -= n;
        }
        if self.world.get(holder).is_some() {
            self.put_in(holder, id);
        }
        Some(id)
    }

    /// `SetItemMaterialType`: on a wearer, the old material's stats off and the new one's on.
    pub(super) fn set_material(&mut self, item: u32, material: i32) {
        let owner = self.item(item).map_or(OBJECT_INVALID, |i| i.owner);
        let worn = self
            .world
            .get(owner)
            .is_some_and(|o| o.equipped.values().any(|i| *i == item));
        if worn {
            self.remove_stats(owner, item);
        }
        if let Some(i) = self.item_mut(item) {
            i.material = material;
        }
        if worn {
            self.add_stats(owner, item);
            // 0x00756540 step 4: the model's part reloaded (`0x006C1400`) when the slot maps to an appearance slot
            // (`0x007480D0`, unread: any worn item is taken as one).
            self.appearance_changed(owner);
        }
        // 0x00756540 step 5: the rune slots sized to the new count (runes.rs).
        self.fit_runes(item);
        // Then the Cost counted again (0x007566DC).
        self.recalculate_cost(item);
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
        value = ((f64::from(value) * 0.33) as i32).max(1);
    }
    value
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
