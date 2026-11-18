//! An item as a save keeps it (issue #20), and an item restored from a save.

use super::{ItemData, ItemProps, ItemTemplate, WEAPON_SLOTS, active_set, stats_of};
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;
use crate::world::state::script_variables::Locals;

/// `SlotItemLocation::PositionToLocation` (0x00797420): an equipment item's saved `Position` as its slot and weapon set. Each
/// float is converted with the x87 rounding mode set to toward zero (`FNSTCW`, `OR 0xC00` at 0x00797432, then `FISTP` for x and,
/// at 0x00797465 and 0x00797472, for y), so it is truncated: slot 2.7 is slot 2.
pub fn position_to_location(position: Vec2) -> (i32, i32) {
    (position.x.trunc() as i32, position.y.trunc() as i32)
}

/// What a save keeps of an item (issue #20), over the template's.
#[derive(Clone, Debug, Default)]
pub struct SavedItem {
    /// The id the save gave it, 0 for any.
    pub id: u32,
    pub resref: String,
    pub tag: String,
    pub stack: i32,
    pub droppable: bool,
    pub damaged: bool,
    pub irremovable: bool,
    pub indestructible: bool,
    pub stealable: bool,
    pub plot: bool,
    pub material: i32,
    pub ability: i32,
    pub value: i32,
    /// The template's Cost as saved (`BaseCost`, field 0x3FD): none where the save has not the field.
    pub base_cost: Option<i32>,
    pub locals: Locals,
    pub props: ItemProps,
    /// The runes' templates in their slots, empty for an empty slot (`ItemSubitemsResRefs`, 1019).
    pub subitems: Vec<String>,
    /// The item's effect record as saved (SavegameEffectList, #318), put back unapplied.
    pub effects: Vec<crate::game::effects::EffectData>,
    /// The visual effect each property put on its holder (`ItemPropertyVFXID`, 1018), parallel to the properties.
    pub property_vfx: Vec<i32>,
    /// The on-hit property whose visual is shown and its power (16233, 16234; item +0x6D8, +0x6DC): none where the save lacks
    /// them, which leaves the template's.
    pub current_vfx: Option<i32>,
    pub current_vfx_power: Option<i32>,
    /// The heraldry byte (16237 = 0x3F6D, item +0x46C): read where the save has it (0x00758340), written where the template has the
    /// field (0x00754020 at 0x007545A4); none where the save lacks it, the template's staying.
    pub heraldry: Option<i32>,
}

/// Where a restored item is.
#[derive(Clone, Copy, Debug)]
pub enum Holding {
    /// In the owner's backpack (the party's for a member of the pool).
    Pack,
    /// Equipped in a slot of a weapon set.
    Slot { slot: i32, set: i32 },
}

/// An item as a save's load puts it back (the item-list loader `ItemLocation::LoadItemList` 0x007626C0 with the global flags'
/// 0x40, which keeps the newly-acquired mark off, and the item's own `CCItem::LoadFromStruct` 0x00758340): under its saved id, with its saved values over its
/// template's, in its owner's slot or backpack. A pack item raises no event; a worn item of the active
/// set raises EQUIP as the Equipment loader's add does (below). An equipped item's stats are not added to its wearer's modifiers: the
/// save's properties already hold them; they are only kept to be taken off again.
pub fn restore_item(f: &mut Functions<'_>, owner: u32, saved: &SavedItem, holding: Holding) -> Option<u32> {
    let mut resref = saved.resref.to_ascii_lowercase();
    // The game makes some items from a base template and a material, naming them for both
    // (gen_im_arm_cht_mas_wms: the massive chest piece in the material wms): no .uti of that name, the
    // base's is the template, the saved material the rest.
    let template = loop {
        if let Some(t) = f.data.and_then(|d| d.item_template(&resref)) {
            break Some(t);
        }
        match resref.rfind('_') {
            Some(at) if at > 0 => resref.truncate(at),
            _ => break None,
        }
    };
    // An item whose template cannot be read (an add-in's, enciphered) is kept all the same, as the save has it: the
    // object, its slot or place in the backpack, its stack and flags; only what the template adds is missing.
    let no_template = template.is_none();
    let t = template.unwrap_or_else(|| {
        f.log.push(format!("restore: no template for item {}", saved.resref));
        resref = saved.resref.to_ascii_lowercase();
        ItemTemplate {
            stack: saved.stack,
            cost: saved.value,
            ..ItemTemplate::default()
        }
    });
    let tag = if !saved.tag.is_empty() {
        saved.tag.clone()
    } else if t.tag.is_empty() {
        resref.clone()
    } else {
        t.tag.clone()
    };
    let id = f.world.add_as(
        (saved.id != 0).then_some(saved.id),
        ObjectType::Item,
        &tag,
        &saved.resref.to_ascii_lowercase(),
        OBJECT_INVALID,
        Vec3::ZERO,
    );
    let mut data = ItemData::of(&t);
    data.no_template = no_template;
    data.stack = saved.stack.max(1);
    data.droppable = saved.droppable;
    data.damaged = saved.damaged;
    data.irremovable = saved.irremovable;
    data.indestructible = saved.indestructible;
    data.stealable = saved.stealable;
    data.plot = saved.plot;
    if saved.material != 0 {
        data.material = saved.material;
    }
    // ItemAbilityID (0x3F3) goes through SetItemAbilityId as it is, 0 and a negative one too (0x00758489-0x00758491): the
    // writer 0x00754020 writes the field for every item (0x007540FA), so every save has it.
    data.ability = saved.ability;
    data.value = saved.value;
    // The loader reads BaseCost over the template's only where the save has the field (`CCItem::LoadFromStruct` 0x00758340,
    // the read at 0x007586B0), even when its value is 0.
    if let Some(cost) = saved.base_cost {
        data.base_cost = cost;
    }
    // The loader (`CCItem::LoadFromStruct` 0x00758340) reads the four property lists only when the property and power lists
    // are there (an item with none writes them empty, which read as absent): it then clears the item's lists and adds each
    // entry through `AddProperty` (0x00756800), which refuses an id the item has; with them absent the template's stand.
    let (stacking_group, crafting_recipe, infinite) = (
        saved.props.stacking_group,
        saved.props.crafting_recipe,
        saved.props.infinite,
    );
    if !saved.props.properties.is_empty() && !saved.props.powers.is_empty() {
        data.props.properties.clear();
        data.props.powers.clear();
        data.props.property_effects.clear();
        data.property_vfx.effects.clear();
        for (at, &id) in saved.props.properties.iter().enumerate() {
            if data.props.properties.contains(&id) {
                continue;
            }
            data.props.properties.push(id);
            data.props.powers.push(saved.props.powers.get(at).copied().unwrap_or(0));
            data.props
                .property_effects
                .push(saved.props.property_effects.get(at).copied().unwrap_or(-1));
            data.property_vfx
                .effects
                .push(saved.property_vfx.get(at).copied().unwrap_or(-1));
        }
    }
    data.props.stacking_group = stacking_group;
    data.props.crafting_recipe = crafting_recipe;
    data.props.infinite = infinite;
    // 16237 (+0x46C), read only where present and set (0x00758340: `HasField`, not unset, `GetUInt8`).
    if let Some(heraldry) = saved.heraldry {
        data.heraldry = i32::from(heraldry as u8); // GetUInt8: one byte
    }
    // 16233 and 16234, read only where present and set (0x00758340).
    if let Some(current) = saved.current_vfx {
        data.property_vfx.current = current;
    }
    if let Some(power) = saved.current_vfx_power {
        data.property_vfx.power = power;
    }
    // The Position's y is a stacking group only in a container's list; in equipment it is the weapon set.
    if !matches!(holding, Holding::Pack) {
        data.props.stacking_group = 0.0;
    }
    let mut locals = t.locals;
    for (k, v) in &saved.locals.ints {
        locals.ints.insert(k.clone(), *v);
    }
    for (k, v) in &saved.locals.floats {
        locals.floats.insert(k.clone(), *v);
    }
    for (k, v) in &saved.locals.strings {
        locals.strings.insert(k.clone(), v.clone());
    }
    for (k, v) in &saved.locals.resources {
        locals.resources.insert(k.clone(), v.clone());
    }
    for (k, v) in &saved.locals.objects {
        locals.objects.insert(k.clone(), *v);
    }
    let (base, material) = (data.base_item, data.material);
    let o = f.world.get_mut(id)?;
    o.item = Some(data);
    o.script = t.script;
    o.locals = locals;
    o.effects = saved.effects.clone().into();
    crate::game::effects::visuals::make_loaded(o);
    // The save's MaterialType goes through SetItemMaterialType (0x00758340), which sizes the slots, then its runes.
    f.fit_runes(id);
    f.restore_runes(id, &saved.subitems);
    match holding {
        Holding::Pack => f.put_in(owner, id),
        Holding::Slot { slot, set } => {
            let active = active_set(f.world, owner);
            let Some(c) = f.world.get_mut(owner) else {
                return Some(id);
            };
            if set == active || !WEAPON_SLOTS.contains(&slot) {
                c.equipped.insert(slot, id);
            } else {
                c.weapon_sets.insert((set, slot), id);
            }
            let (area, position) = (c.area, c.position);
            let applied = (set == active || !WEAPON_SLOTS.contains(&slot))
                .then(|| f.data.map(|d| stats_of(d, base, material)))
                .flatten()
                .unwrap_or_default();
            if let Some(o) = f.world.get_mut(id) {
                o.area = area;
                o.position = position;
                if let Some(i) = &mut o.item {
                    i.owner = owner;
                    i.applied = applied;
                }
            }
            // The style is not saved (the creature's writer 0x006B2470 writes none of the combat data, its restore
            // 0x006BE980 calls neither 0x006B8D40 nor 0x006BDC70; DAOLib dev/ITEMS.md, "When it is recomputed",
            // a9c9692): the Equipment loader (0x00797F70, vtable slot 27) sets the active set, then adds the items
            // (0x007626C0), and each active-set item's add callback runs the on-equip, whose recompute (0x006C1808)
            // is the style's. So it is worked out here as the on-equip of each item of the active set, after it
            // is placed, not for a stowed set's. The loader adds each item through the location's slot +4
            // (ItemLocation's add 0x00762240), whose every success joins at 0x00762558: item +0x4E8 set, then slot +0x54.
            // The same on-equip works the weapon condition out again and moves the conditional passives with it
            // (`0x0071B970` at `0x006C18A8`, outside the creature +0xC58 test that keeps a restored creature's items'
            // stats off: `crate::game::abilities::passives::properties_loaded`; #303).
            // The on-equip's replay of the item's record (holder slot 5, 0x006C1859) outside the weapons' slots, and a hand
            // item's stealth and ghost treatments (0x006C1881, 0x006C1893), run on a load's equip too: 0x006C16E0's +0xC58
            // test keeps only the stats (0x0071B3C0, 0x00759A40) off a restored creature, they are after it, before
            // 0x0071B970 (#318); the creature's stealth and ghost are read before its equipment (0x006BED06, 0x006BED8A, the
            // equipment at 0x006BEF69 of 0x006BE980). `equip_event` does them.
            // The on-equip ends in EQUIP (event 0xB) delivered at once, with the slot and the equip-by-player bit (0x80 of
            // 0x00C371B4: a load has 0x40 and not it), unless the item is made ammunition (0x006C16E0: IsEventEnabled(0xB),
            // then +0x5D0). The Equipment's add callback calls the on-equip for an item the add did not merge into a
            // stack (ItemMove +0x30, 0x00762240; a fresh load never merges). It is the event player_core's
            // `ItemSet_Update` answers (and the enchantment's), which puts a worn set's "Item Set Bonus" (ability 200253)
            // on a creature whose save lists no effect for it: a party-pool member's list is never saved (#422).
            if set == active || !WEAPON_SLOTS.contains(&slot) {
                f.equip_event(super::EVENT_EQUIP, owner, id, slot);
            }
        }
    }
    Some(id)
}

/// What a save keeps of the party's `Inventory` (the struct `Inventory::Load` 0x00740790 reads).
#[derive(Clone, Copy, Debug, Default)]
pub struct SavedInventory<'a> {
    /// The purse (Money 16212, `Money::Load` 0x007CA0C0).
    pub money: i32,
    /// MaxItems, none where the record lacks it.
    pub max_items: Option<i32>,
    /// SavegameCraftingRecipeList (0x3F63, 16227), none where the save has not the field.
    pub recipes: Option<&'a [i32]>,
    /// The backpack's list (the location at Inventory +0x8).
    pub backpack: &'a [SavedItem],
    /// The plot items' list (the location at Inventory +0x18).
    pub plot_items: &'a [SavedItem],
}

/// `Inventory::Load` (0x00740790): the party's inventory from its save. The backpack's list, then the plot items' (each
/// location's load through slot 0x70, 0x007407CC and 0x007407DE: every item, in its list's order, into the party's pack),
/// then the purse (slot 0x1C, 0x007407F0), then the recipes: where the save has the list (`HasField` 0x3F63 at 0x007407F9)
/// the known ones are cleared (0x0074082C) and each saved id appended unless it is there already (`IndexOf` 0x0074086D,
/// `push_back` 0x0074087E only on -1); without it they are left as they are.
///
/// The backpack's load (`Backpack::Load` 0x0080D160 -> `ListItemLocation::LoadItemList` 0x007CA990) reads MaxItems into the
/// location's limit before its list, whatever it reads, 0 and below included (0x007CA9C6). The purse is written by the
/// attribute's own setter (`Money::Load` 0x007CA0C0, slot 0x54 at 0x007CA0FA), not `Money::Add`: its change byte is not set.
///
/// Not ported: the reference's null test after `GetStructFieldRef` (0x00740817), which `HasField` has already answered;
/// the list's address (0x00740821) and each id's attribute wrapper (0x00740859, 0x0074088F), the exe's own plumbing.
pub fn inventory_load(f: &mut Functions<'_>, party: u32, saved: &SavedInventory<'_>) {
    if let Some(slots) = saved.max_items {
        f.world.set_max_slots(party, slots);
    }
    for item in saved.backpack.iter().chain(saved.plot_items) {
        restore_item(f, party, item, Holding::Pack);
    }
    if let Some(p) = f.world.get_mut(party) {
        p.state.insert(crate::game::items::money::MONEY, saved.money);
    }
    if let Some(recipes) = saved.recipes {
        if let Some(p) = f.world.get_mut(party) {
            p.recipes.clear();
        }
        for &recipe in recipes {
            crate::game::crafting::learn_recipe(f.world, party, recipe);
        }
    }
}

/// ItemSubitemsResRefs from an item's rune slots (the writer 0x00754020): none where every slot is empty, else each
/// slot's rune's template, empty for an empty slot or a rune gone.
pub fn saved_subitems(world: &World, runes: &[u32]) -> Vec<String> {
    if runes.iter().all(|r| *r == OBJECT_INVALID) {
        Vec::new()
    } else {
        runes
            .iter()
            .map(|r| world.get(*r).map_or(String::new(), |o| o.resref.clone()))
            .collect()
    }
}

/// ItemPropertyVFXID (1018) as the writer 0x00754020 writes it for every item: one id per property, -1 for a property
/// that put no visual on.
pub fn saved_property_vfx(effects: &[i32], properties: usize) -> Vec<i32> {
    let mut ids = effects.to_vec();
    ids.resize(properties, -1);
    ids
}

/// A saved tag is "" where it equals the template's resref (the loader maps "" back to it): `CCObject::SaveToStruct`
/// (0x00697EE0) compares the tag (+0xB8) with the resref (+0x1CC) by `std::operator==` (0x004C0DE0 at 0x00698197, an exact
/// `wstring::compare`), so a tag differing from the resref only in case is written as it is.
pub fn tag_of(tag: &str, template: &str) -> String {
    if tag == template { String::new() } else { tag.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CCObject::SaveToStruct` (0x00697EE0): the tag equal to the resref (+0x1CC) is written as "" (0x006981A9), the
    /// comparison exact (`std::operator==` 0x004C0DE0 at 0x00698197); any other tag is written as it is.
    #[test]
    fn save_to_struct_0x00697ee0_saves_a_tag_equal_to_the_resref_empty() {
        assert_eq!(tag_of("gen00fl_alistair", "gen00fl_alistair"), "");
        assert_eq!(tag_of("alistair", "gen00fl_alistair"), "alistair");
    }

    /// `CCItem::SaveToStruct` (0x00754020): with every rune slot -1 the scan (0x007541C2 to 0x007541E9) finds none and
    /// the list is resized to 0 (0x007541EB): ItemSubitemsResRefs is written empty, not one blank per slot.
    #[test]
    fn save_to_struct_0x00754020_writes_no_subitems_where_every_slot_is_empty() {
        let w = World::default();
        assert!(saved_subitems(&w, &[OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID]).is_empty());
        assert!(saved_subitems(&w, &[]).is_empty());
    }

    /// `CCItem::SaveToStruct` (0x00754020): with any slot filled the list is one entry per slot (ResizeList(count) at
    /// 0x007541FB), in slot order, each the rune's template (+0x1CC, 0x0075424A); an empty slot's entry is the blank
    /// string, since GetItemById(-1) finds nothing (JZ at 0x00754248).
    #[test]
    fn save_to_struct_0x00754020_writes_one_subitem_per_slot_once_any_is_filled() {
        let mut w = World::default();
        let a = w.add(ObjectType::Item, "rune_a", "gen_im_rune_a", OBJECT_INVALID, Vec3::ZERO);
        let b = w.add(ObjectType::Item, "rune_b", "gen_im_rune_b", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(
            saved_subitems(&w, &[OBJECT_INVALID, a, OBJECT_INVALID, b]),
            ["", "gen_im_rune_a", "", "gen_im_rune_b"]
        );
    }

    /// `CCItem::SaveToStruct` (0x00754020): a slot naming a rune that is gone writes the blank string (GetItemById
    /// 0x005D5870 answers null, JZ at 0x00754248 skips the assignment), and the slot still counts as filled for the scan.
    #[test]
    fn save_to_struct_0x00754020_writes_a_blank_for_a_rune_that_is_gone() {
        let w = World::default();
        assert_eq!(
            saved_subitems(&w, &[OBJECT_INVALID, 777]),
            [String::new(), String::new()]
        );
    }

    /// `CCItem::SaveToStruct` (0x00754020): ItemPropertyVFXID (1018) is resized to the property count with the others
    /// (0x0075433E) and each entry read from +0x6CC (0x00754419), whose entries `SetPropertyVfxId` (0x007536C0) fills with -1:
    /// a property that put no visual on writes -1, and the list is as long as the properties.
    #[test]
    fn save_to_struct_0x00754020_writes_one_visual_id_per_property_minus_one_for_none() {
        assert_eq!(saved_property_vfx(&[], 3), [-1, -1, -1]);
        assert_eq!(saved_property_vfx(&[41], 3), [41, -1, -1]);
        assert_eq!(saved_property_vfx(&[41, 42], 2), [41, 42]);
    }

    /// `CCParty::Load` (0x00637D50) reads the party's inventory with the global flag 2 set (0x00637F4A-0x00637F7A): a saved
    /// item goes into the party's pack and raises no INVENTORY_ADDED, to the party or anyone. The flag holds back the
    /// inventory events alone: the party's `OnItemAdded` still tells the pool of an item's ability.
    #[test]
    fn ccparty_load_0x00637d50_a_saved_pack_item_enters_the_party_quietly() {
        let mut w = World::default();
        let party = w.party();
        w.truncate_queue(0);
        let saved = SavedItem {
            resref: "gen_im_potion".into(),
            stack: 1,
            ..SavedItem::default()
        };
        let id = restore_item(&mut Functions::new(&mut w), party, &saved, Holding::Pack).unwrap();
        assert!(w.get(w.pack_of(party)).unwrap().inventory.contains(&id));
        assert!(
            w.pending_events()
                .iter()
                .all(|(_, q)| q.event.kind != crate::game::items::EVENT_INVENTORY_ADDED)
        );
    }

    /// `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0) loads a save's placeable with the global item flags |= 2 (0x0074F11C,
    /// put back at 0x0074F1B6) around its template and its `LoadFromStruct` (0x0074F1A3), which reads its item list: an item
    /// the save put in it is there and queues no INVENTORY_ADDED; one added once the load is over queues one to the placeable.
    #[test]
    fn load_from_area_instance_0x0074f11c_a_saved_placeables_items_come_back_with_no_inventory_added() {
        let mut w = World::default();
        let area = w.module();
        let chest = w.add(ObjectType::Placeable, "c", "c", area, Vec3::ZERO);
        let later = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            stack: 1,
            ability: -1,
            ..ItemTemplate::default()
        });
        // No ability (200000, the shipped items' none): an item ability would queue its own events.
        data.ability = 200_000;
        w.get_mut(later).unwrap().item = Some(data);
        w.truncate_queue(0);
        let saved = SavedItem {
            resref: "gen_im_potion".into(),
            stack: 1,
            ..SavedItem::default()
        };
        let mut f = Functions::new(&mut w);
        let loaded = restore_item(&mut f, chest, &saved, Holding::Pack).unwrap();
        assert!(f.world.get(chest).unwrap().inventory.contains(&loaded));
        let added = |w: &World| -> Vec<(u32, u32)> {
            w.pending_events()
                .iter()
                .filter(|(_, q)| q.event.kind == crate::game::items::EVENT_INVENTORY_ADDED)
                .filter_map(|(to, q)| q.event.objects.first().map(|&item| (*to, item)))
                .collect()
        };
        assert!(added(f.world).is_empty());
        assert!(f.add_item(later, chest));
        assert_eq!(added(f.world), [(chest, later)]);
    }

    fn item(tag: &str) -> SavedItem {
        SavedItem {
            resref: "gen_im_potion".into(),
            tag: tag.into(),
            stack: 1,
            ..SavedItem::default()
        }
    }

    fn pack_tags(w: &World, party: u32) -> Vec<String> {
        w.get(w.pack_of(party))
            .unwrap()
            .inventory
            .iter()
            .map(|&i| w.get(i).unwrap().tag.clone())
            .collect()
    }

    /// `Inventory::Load` (0x00740790): the backpack's list is loaded first (0x007407CC), each item into the party's pack in
    /// the list's order.
    #[test]
    fn inventory_load_0x00740790_restores_the_backpack_in_its_order() {
        let mut w = World::default();
        let party = w.party();
        let backpack = [item("a"), item("b"), item("c")];
        let saved = SavedInventory {
            backpack: &backpack,
            ..SavedInventory::default()
        };
        inventory_load(&mut Functions::new(&mut w), party, &saved);
        assert_eq!(pack_tags(&w, party), ["a", "b", "c"]);
    }

    /// `Inventory::Load` (0x00740790): the plot items' list is loaded after the backpack's (0x007407DE), into the same pack.
    #[test]
    fn inventory_load_0x00740790_restores_the_plot_items_after_the_backpack() {
        let mut w = World::default();
        let party = w.party();
        let plot_item = |tag| SavedItem {
            plot: true,
            ..item(tag)
        };
        let (backpack, plot) = ([item("a"), item("b")], [plot_item("p"), plot_item("q")]);
        let saved = SavedInventory {
            backpack: &backpack,
            plot_items: &plot,
            ..SavedInventory::default()
        };
        inventory_load(&mut Functions::new(&mut w), party, &saved);
        assert_eq!(pack_tags(&w, party), ["a", "b", "p", "q"]);
    }

    /// `Inventory::Load` (0x00740790): the purse is the saved money (`Money::Load` 0x007CA0C0 through slot 0x1C, 0x007407F0),
    /// written by the attribute's setter (0x007CA0FA): the change byte, which only `Money::Add` and `Subtract` set, stays
    /// clear.
    #[test]
    fn inventory_load_0x00740790_sets_the_purse_to_the_saved_money() {
        let mut w = World::default();
        let party = w.party();
        w.set_money(party, 7);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, party));
        let saved = SavedInventory {
            money: 1234,
            ..SavedInventory::default()
        };
        inventory_load(&mut Functions::new(&mut w), party, &saved);
        assert_eq!(w.money(party), 1234);
        assert!(!crate::game::party::member_gui_stats::take_money_changed(&mut w, party));
    }

    /// `Inventory::Load` (0x00740790): the backpack's load (`Backpack::Load` 0x0080D160) sets the limit to the saved MaxItems
    /// whatever it is, 0 included (no test before the setter at 0x007CA9C6); a record without it leaves the limit.
    #[test]
    fn inventory_load_0x00740790_sets_the_backpack_limit_to_the_saved_max_items() {
        let mut w = World::default();
        let party = w.party();
        let saved = SavedInventory {
            max_items: Some(125),
            ..SavedInventory::default()
        };
        inventory_load(&mut Functions::new(&mut w), party, &saved);
        assert_eq!(w.max_slots(party), 125);
        inventory_load(&mut Functions::new(&mut w), party, &SavedInventory::default());
        assert_eq!(w.max_slots(party), 125);
        let saved = SavedInventory {
            max_items: Some(0),
            ..SavedInventory::default()
        };
        inventory_load(&mut Functions::new(&mut w), party, &saved);
        assert_eq!(w.max_slots(party), 0);
    }

    /// `Inventory::Load` (0x00740790): with the recipe list (0x3F63) in the save, the known recipes are cleared
    /// (0x0074082C) and the saved ids appended in order.
    #[test]
    fn inventory_load_0x00740790_replaces_the_known_recipes_with_the_saved_list() {
        let mut w = World::default();
        let party = w.party();
        *w.party_recipes_mut() = vec![9, 4];
        let saved = SavedInventory {
            recipes: Some(&[3, 5, 1]),
            ..SavedInventory::default()
        };
        inventory_load(&mut Functions::new(&mut w), party, &saved);
        assert_eq!(w.party_recipes(), [3, 5, 1]);
    }

    /// `Inventory::Load` (0x00740790): an id already in the list is not appended again (`IndexOf` 0x0074086D, `push_back`
    /// only on -1), so a repeated id keeps its first place.
    #[test]
    fn inventory_load_0x00740790_keeps_a_repeated_recipe_once_at_its_first_place() {
        let mut w = World::default();
        let party = w.party();
        let saved = SavedInventory {
            recipes: Some(&[3, 5, 3, 1, 5]),
            ..SavedInventory::default()
        };
        inventory_load(&mut Functions::new(&mut w), party, &saved);
        assert_eq!(w.party_recipes(), [3, 5, 1]);
    }

    /// `Inventory::Load` (0x00740790): without the recipe list (`HasField` 0x3F63 false, the jump at 0x00740800) the known
    /// recipes are not touched.
    #[test]
    fn inventory_load_0x00740790_leaves_the_recipes_without_the_list() {
        let mut w = World::default();
        let party = w.party();
        *w.party_recipes_mut() = vec![9, 4];
        inventory_load(&mut Functions::new(&mut w), party, &SavedInventory::default());
        assert_eq!(w.party_recipes(), [9, 4]);
    }

    /// `Inventory::Load` (0x00740790): a present but empty list still clears the known recipes (the Clear at 0x0074082C
    /// comes before the count is read, 0x00740835).
    #[test]
    fn inventory_load_0x00740790_an_empty_recipe_list_clears_the_known_ones() {
        let mut w = World::default();
        let party = w.party();
        *w.party_recipes_mut() = vec![9];
        let saved = SavedInventory {
            recipes: Some(&[]),
            ..SavedInventory::default()
        };
        inventory_load(&mut Functions::new(&mut w), party, &saved);
        assert!(w.party_recipes().is_empty());
    }

    /// `CCObject::SaveToStruct` (0x00697EE0): `wstring::compare` minds case, so a tag differing from the resref only in
    /// case is not equal to it and is written whole, its case kept through a load.
    #[test]
    fn save_to_struct_0x00697ee0_keeps_a_tag_differing_from_the_resref_in_case() {
        assert_eq!(tag_of("GEN00FL_Alistair", "gen00fl_alistair"), "GEN00FL_Alistair");
    }
}

#[cfg(test)]
mod saved_list_tests {
    use super::*;

    /// One id per property: a list shorter than the properties is filled with -1, a longer one cut.
    #[test]
    fn the_property_visuals_are_one_per_property() {
        assert_eq!(saved_property_vfx(&[7], 3), [7, -1, -1]);
        assert_eq!(saved_property_vfx(&[7, 8, 9], 2), [7, 8]);
        assert!(saved_property_vfx(&[], 0).is_empty());
    }

    /// No list for an item with every slot empty; else a name per slot, empty for an empty slot or a rune gone.
    #[test]
    fn the_subitems_are_the_runes_templates_slot_by_slot() {
        let mut world = World::default();
        let rune = world.add(ObjectType::Item, "rune", "gen_im_rune", 0, Vec3::ZERO);
        assert!(saved_subitems(&world, &[OBJECT_INVALID, OBJECT_INVALID]).is_empty());
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        assert_eq!(
            saved_subitems(&world, &[OBJECT_INVALID, rune, GONE]),
            ["", "gen_im_rune", ""]
        );
    }
}
